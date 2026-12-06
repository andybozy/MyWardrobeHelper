mod dates;
mod device_sessions;
mod media;
mod media_recovery;
pub(crate) use crate::repositories::ItemMediaListing;
pub(crate) use media::AttachedMediaBatch;
pub mod operator_login;
mod patch;
mod references;

use crate::error::{ITEM_MISSING, MEDIA_MISSING, TAG_MISSING, TRIP_MISSING};
pub(crate) use dates::is_valid_iso_date;
use dates::{
    normalize_date_optional, normalize_production_date, normalize_recorded_use_dates,
    normalize_suggestion_dates, validate_trip_date_order,
};
use references::{
    ReferenceKind, optional_reference, reference_field, validate_binding, validate_reference,
};

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::domain::{
    CompletePairingInput, DeviceSession, EXTERNAL_ITEM_SUGGESTION_FORMAT, HealthSnapshot, Item,
    ItemFilter, ItemMedia, ItemPhotoAnalysisSuggestion, Location, MoveItemInput, MoveItemResult,
    Movement, NewItem, NewLocation, NewPairingApproval, NewPhysicalTag, NewTrip, NewTripItem,
    PairingApproval, PhysicalTag, ResolvePhysicalTagInput, ResolvedPhysicalTag, Trip, TripItem,
    TrustedDevice, TrustedDeviceBundle, UpdateItemInput, UpdatePhysicalTagInput, UpdateTripInput,
    UpdateTripItemInput,
};
use crate::error::{AppError, AppResult};
use crate::infra::{CodexItemAnalyzer, MediaStorage, TrustedDeviceAuthority, log_audit};
use crate::repositories::SqliteWardrobeRepository;

#[derive(Debug, Clone)]
pub struct WardrobeService {
    repository: SqliteWardrobeRepository,
    media_storage: MediaStorage,
    codex_item_analyzer: CodexItemAnalyzer,
    trusted_device_authority: TrustedDeviceAuthority,
}

const SEASONS: &[&str] = &["spring", "summer", "autumn", "fall", "winter"];
const CROCKFORD_BASE32: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

const EXTERNAL_ITEM_SUGGESTION_BOOTSTRAP_PROMPT: &str = r#"You are helping me catalog one wardrobe item in MyWardrobeHelper.

When I send one photo of one garment, shoe, bag, or accessory, reply with JSON only and no markdown commentary.

Return exactly this envelope:
{
  "format": "MWH_ITEM_SUGGESTION_V1",
  "suggestion": {
    "name": string|null,
    "category": string|null,
    "subcategory": string|null,
    "brand": string|null,
    "size": string|null,
    "color_primary": string|null,
    "color_secondary": string|null,
    "material": string|null,
    "season": string|null,
    "usage_contexts": string[],
    "formality": string|null,
    "status": string|null,
    "lifecycle_state": string|null,
    "remembered_last_used": string|null,
    "recorded_use_dates": string[],
    "production_date": string|null,
    "acquired_on": string|null,
    "purchase_price": number|null,
    "acquisition_source": string|null,
    "provenance_type": string|null,
    "care_instructions": string|null,
    "last_cleaned_on": string|null,
    "last_repaired_on": string|null,
    "needs_repair": boolean|null,
    "condition_level": string|null,
    "condition_issues": string[],
    "fit_notes": string|null,
    "alteration_notes": string|null,
    "notes": string|null,
    "summary": string,
    "warnings": string[]
  }
}

Rules:
- Use null for unknown fields, never empty strings.
- Keep all text short and user-facing.
- Base every non-null value only on what is visible in the photo.
- `category` should stay broad, such as Outerwear, Tops, Bottoms, Footwear, Accessories, Bags, Formalwear, Activewear, Swimwear, Sleepwear, or Other.
- `usage_contexts` may include seasonal or activity contexts such as winter, summer, skiing, tennis, or swimming when they are visually justified.
- `condition_level` and `condition_issues` should stay conservative and only mention visible wear.
- `summary` must be one short sentence about what appears visible.
- `warnings` should contain short uncertainty notes, or [] when there are none.
- Do not add extra keys.
- Do not wrap the JSON in prose.

Reuse these exact rules for every future item photo in this chat."#;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportedItemSuggestionEnvelope {
    format: String,
    suggestion: ImportedItemSuggestionPayload,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportedItemSuggestionPayload {
    name: Option<String>,
    category: Option<String>,
    subcategory: Option<String>,
    brand: Option<String>,
    size: Option<String>,
    color_primary: Option<String>,
    color_secondary: Option<String>,
    material: Option<String>,
    season: Option<String>,
    #[serde(default)]
    usage_contexts: Vec<String>,
    formality: Option<String>,
    status: Option<String>,
    lifecycle_state: Option<String>,
    remembered_last_used: Option<String>,
    #[serde(default)]
    recorded_use_dates: Vec<String>,
    production_date: Option<String>,
    acquired_on: Option<String>,
    purchase_price: Option<f64>,
    acquisition_source: Option<String>,
    provenance_type: Option<String>,
    care_instructions: Option<String>,
    last_cleaned_on: Option<String>,
    last_repaired_on: Option<String>,
    needs_repair: Option<bool>,
    condition_level: Option<String>,
    #[serde(default)]
    condition_issues: Vec<String>,
    fit_notes: Option<String>,
    alteration_notes: Option<String>,
    notes: Option<String>,
    summary: String,
    #[serde(default)]
    warnings: Vec<String>,
}

impl WardrobeService {
    pub fn new(
        repository: SqliteWardrobeRepository,
        media_storage: MediaStorage,
        codex_item_analyzer: CodexItemAnalyzer,
        trusted_device_authority: TrustedDeviceAuthority,
    ) -> Self {
        Self {
            repository,
            media_storage,
            codex_item_analyzer,
            trusted_device_authority,
        }
    }

    pub async fn health(&self) -> AppResult<HealthSnapshot> {
        self.repository.health_snapshot().await
    }

    pub async fn create_item(&self, input: NewItem) -> AppResult<Item> {
        let usage_contexts = normalize_usage_contexts(input.usage_contexts, input.season)?;
        let normalized = NewItem {
            name: require_name("name", "item name", input.name)?,
            category: normalize_optional(input.category),
            subcategory: normalize_optional(input.subcategory),
            brand: normalize_optional(input.brand),
            size: normalize_optional(input.size),
            color_primary: normalize_optional(input.color_primary),
            color_secondary: normalize_optional(input.color_secondary),
            material: normalize_optional(input.material),
            season: derive_primary_season(&usage_contexts),
            usage_contexts,
            formality: normalize_optional(input.formality),
            status: normalize_optional(input.status),
            lifecycle_state: normalize_lifecycle_state(input.lifecycle_state)?,
            current_location_id: optional_reference(
                "current_location_id",
                input.current_location_id,
            )?,
            remembered_last_used: normalize_optional(input.remembered_last_used),
            recorded_use_dates: normalize_recorded_use_dates(input.recorded_use_dates)?,
            production_date: normalize_production_date(input.production_date)?,
            acquired_on: normalize_date_optional("acquired_on", input.acquired_on)?,
            purchase_price: normalize_price_optional(input.purchase_price)?,
            acquisition_source: normalize_optional(input.acquisition_source),
            provenance_type: normalize_provenance_type(input.provenance_type)?,
            care_instructions: normalize_optional(input.care_instructions),
            last_cleaned_on: normalize_date_optional("last_cleaned_on", input.last_cleaned_on)?,
            last_repaired_on: normalize_date_optional("last_repaired_on", input.last_repaired_on)?,
            needs_repair: input.needs_repair,
            condition_level: normalize_condition_level(input.condition_level)?,
            condition_issues: normalize_string_list(input.condition_issues),
            fit_notes: normalize_optional(input.fit_notes),
            alteration_notes: normalize_optional(input.alteration_notes),
            notes: normalize_optional(input.notes),
        };

        let mut connection = self.repository.connect().await?;
        let mut transaction =
            SqliteWardrobeRepository::begin_wardrobe_write(&mut connection).await?;
        if let Some(location_id) = &normalized.current_location_id {
            validate_reference(&mut transaction, ReferenceKind::Location, location_id).await?;
        }
        let item = SqliteWardrobeRepository::create_item_on(
            &mut transaction,
            &generate_id("item"),
            &normalized,
        )
        .await?;
        SqliteWardrobeRepository::commit_wardrobe_transaction(transaction).await?;
        audit(
            "item.create",
            serde_json::json!({
                "item_id": item.id,
                "name": item.name,
                "category": item.category,
                "status": item.status,
            }),
        );
        Ok(item)
    }

    pub async fn list_items(&self) -> AppResult<Vec<Item>> {
        self.list_items_filtered(ItemFilter::default()).await
    }

    pub async fn list_items_filtered(&self, filter: ItemFilter) -> AppResult<Vec<Item>> {
        let normalized = ItemFilter {
            query: normalize_optional(filter.query),
            category: normalize_optional(filter.category),
            brand: normalize_optional(filter.brand),
            season: normalize_optional(filter.season),
            current_location_id: normalize_optional(filter.current_location_id),
            status: normalize_optional(filter.status),
        };

        self.repository.list_items_filtered(&normalized).await
    }

    pub async fn get_item(&self, id: &str) -> AppResult<Option<Item>> {
        let item_id = reference_field("item_id", id)?;
        self.repository.get_item(item_id).await
    }

    pub async fn update_item(&self, item_id: &str, input: UpdateItemInput) -> AppResult<Item> {
        let item_id = reference_field("item_id", item_id)?;
        let usage_contexts = normalize_usage_contexts(input.usage_contexts, input.season)?;
        let normalized = UpdateItemInput {
            name: require_name("name", "item name", input.name)?,
            category: normalize_optional(input.category),
            subcategory: normalize_optional(input.subcategory),
            brand: normalize_optional(input.brand),
            size: normalize_optional(input.size),
            color_primary: normalize_optional(input.color_primary),
            color_secondary: normalize_optional(input.color_secondary),
            material: normalize_optional(input.material),
            season: derive_primary_season(&usage_contexts),
            usage_contexts,
            formality: normalize_optional(input.formality),
            status: normalize_optional(input.status),
            lifecycle_state: normalize_lifecycle_state(input.lifecycle_state)?,
            current_location_id: optional_reference(
                "current_location_id",
                input.current_location_id,
            )?,
            remembered_last_used: normalize_optional(input.remembered_last_used),
            recorded_use_dates: normalize_recorded_use_dates(input.recorded_use_dates)?,
            production_date: normalize_production_date(input.production_date)?,
            acquired_on: normalize_date_optional("acquired_on", input.acquired_on)?,
            purchase_price: normalize_price_optional(input.purchase_price)?,
            acquisition_source: normalize_optional(input.acquisition_source),
            provenance_type: normalize_provenance_type(input.provenance_type)?,
            care_instructions: normalize_optional(input.care_instructions),
            last_cleaned_on: normalize_date_optional("last_cleaned_on", input.last_cleaned_on)?,
            last_repaired_on: normalize_date_optional("last_repaired_on", input.last_repaired_on)?,
            needs_repair: input.needs_repair,
            condition_level: normalize_condition_level(input.condition_level)?,
            condition_issues: normalize_string_list(input.condition_issues),
            fit_notes: normalize_optional(input.fit_notes),
            alteration_notes: normalize_optional(input.alteration_notes),
            notes: normalize_optional(input.notes),
        };

        let mut connection = self.repository.connect().await?;
        let mut transaction =
            SqliteWardrobeRepository::begin_wardrobe_write(&mut connection).await?;
        if !SqliteWardrobeRepository::item_exists_on(&mut transaction, item_id).await? {
            return Err(ITEM_MISSING);
        }
        if let Some(location_id) = &normalized.current_location_id {
            validate_reference(&mut transaction, ReferenceKind::Location, location_id).await?;
        }
        let item =
            SqliteWardrobeRepository::update_item_on(&mut transaction, item_id, &normalized, None)
                .await?
                .ok_or(ITEM_MISSING)?;
        SqliteWardrobeRepository::commit_wardrobe_transaction(transaction).await?;
        audit(
            "item.update",
            serde_json::json!({
                "item_id": item.id,
                "name": item.name,
                "category": item.category,
                "status": item.status,
            }),
        );
        Ok(item)
    }

    pub async fn list_item_media(&self, item_id: &str) -> AppResult<Vec<ItemMedia>> {
        let item_id = reference_field("item_id", item_id)?;
        if self.repository.get_item(item_id).await?.is_none() {
            return Err(ITEM_MISSING);
        }

        self.repository.list_item_media(item_id).await
    }

    pub async fn delete_item(&self, item_id: &str) -> AppResult<()> {
        let item_id = reference_field("item_id", item_id)?;
        let media_guard = self.media_storage.media_write_guard().await?;
        let mut connection = self.repository.connect().await?;
        let mut transaction =
            SqliteWardrobeRepository::begin_wardrobe_write(&mut connection).await?;
        let item = SqliteWardrobeRepository::get_item_on(&mut transaction, item_id)
            .await?
            .ok_or(ITEM_MISSING)?;
        let media_paths =
            SqliteWardrobeRepository::item_media_paths_on(&mut transaction, item_id).await?;
        if !SqliteWardrobeRepository::delete_item_on(&mut transaction, item_id).await? {
            return Err(ITEM_MISSING);
        }
        let deleted_tag_count = SqliteWardrobeRepository::delete_physical_tags_for_bound_entity_on(
            &mut transaction,
            "item",
            item_id,
        )
        .await?;
        for path in &media_paths {
            self.queue_owned_media_deletion(&mut transaction, item_id, path)
                .await?;
        }
        SqliteWardrobeRepository::commit_wardrobe_transaction(transaction).await?;
        drop(media_guard);

        audit(
            "item.delete",
            serde_json::json!({
                "item_id": item.id,
                "name": item.name,
                "deleted_media_count": media_paths.len(),
                "deleted_bound_tag_count": deleted_tag_count,
            }),
        );
        self.try_media_deletion_cleanup().await;
        Ok(())
    }

    pub async fn delete_item_media(&self, item_id: &str, media_id: &str) -> AppResult<()> {
        let item_id = reference_field("item_id", item_id)?;
        let media_id = reference_field("media_id", media_id)?;
        let media_guard = self.media_storage.media_write_guard().await?;
        let mut connection = self.repository.connect().await?;
        let mut transaction =
            SqliteWardrobeRepository::begin_wardrobe_write(&mut connection).await?;
        if !SqliteWardrobeRepository::item_exists_on(&mut transaction, item_id).await? {
            return Err(ITEM_MISSING);
        }
        let (path, media_kind) =
            SqliteWardrobeRepository::delete_item_media_on(&mut transaction, item_id, media_id)
                .await?
                .ok_or(MEDIA_MISSING)?;
        self.queue_owned_media_deletion(&mut transaction, item_id, &path)
            .await?;
        SqliteWardrobeRepository::commit_wardrobe_transaction(transaction).await?;
        drop(media_guard);

        audit(
            "item.media.delete",
            serde_json::json!({
                "item_id": item_id,
                "media_id": media_id,
                "media_kind": media_kind,
            }),
        );
        self.try_media_deletion_cleanup().await;
        Ok(())
    }

    async fn queue_owned_media_deletion(
        &self,
        transaction: &mut sqlx::SqliteConnection,
        item_id: &str,
        path: &str,
    ) -> AppResult<()> {
        if media::is_scoped_media_path(item_id, path) {
            if SqliteWardrobeRepository::get_media_deletion_on(transaction, path)
                .await?
                .is_some()
            {
                return Ok(());
            }
            let mut identity = self.media_storage.queued_media_identity(item_id, path)?;
            if let Some(current) = identity.as_deref() {
                let pending =
                    SqliteWardrobeRepository::list_media_deletions_on(transaction).await?;
                for entry in pending {
                    if self.media_storage.media_reference_may_alias(
                        path,
                        &entry.relative_path,
                        Some(current),
                    )? {
                        // This spelling already points at a queued destination. Preserve its
                        // original proof and leave the alias unable to authorize a removal.
                        identity = None;
                        break;
                    }
                }
            }
            SqliteWardrobeRepository::enqueue_media_deletion_on(
                transaction,
                path,
                item_id,
                identity.as_deref(),
            )
            .await?;
        } else {
            crate::infra::log_operation(
                crate::infra::LogLevel::Warn,
                "media.recovery",
                "Ignored a stored media path outside its owning item",
                serde_json::json!({ "item_id": item_id }),
            );
        }
        Ok(())
    }

    async fn try_media_deletion_cleanup(&self) {
        if self.collect_media_deletions().await.is_err() {
            crate::infra::log_operation(
                crate::infra::LogLevel::Warn,
                "media.recovery",
                "Committed media deletion is pending filesystem cleanup",
                serde_json::json!({}),
            );
        }
    }

    pub async fn move_item(
        &self,
        item_id: &str,
        input: MoveItemInput,
    ) -> AppResult<MoveItemResult> {
        let item_id = reference_field("item_id", item_id)?;
        let normalized = MoveItemInput {
            to_location_id: optional_reference("to_location_id", input.to_location_id)?,
            reason: normalize_optional(input.reason),
            notes: normalize_optional(input.notes),
        };

        let mut connection = self.repository.connect().await?;
        let mut transaction =
            SqliteWardrobeRepository::begin_wardrobe_write(&mut connection).await?;
        if !SqliteWardrobeRepository::item_exists_on(&mut transaction, item_id).await? {
            return Err(ITEM_MISSING);
        }
        if let Some(location_id) = &normalized.to_location_id {
            validate_reference(&mut transaction, ReferenceKind::Location, location_id).await?;
        }
        let result = SqliteWardrobeRepository::move_item_on(
            &mut transaction,
            &generate_id("movement"),
            item_id,
            &normalized,
        )
        .await?;
        SqliteWardrobeRepository::commit_wardrobe_transaction(transaction).await?;
        audit(
            "item.move",
            serde_json::json!({
                "item_id": result.item.id,
                "movement_id": result.movement.id,
                "from_location_id": result.movement.from_location_id,
                "to_location_id": result.movement.to_location_id,
                "reason": result.movement.reason,
            }),
        );
        Ok(result)
    }

    pub async fn get_item_movements(&self, item_id: &str) -> AppResult<Vec<Movement>> {
        let item_id = reference_field("item_id", item_id)?;
        if self.repository.get_item(item_id).await?.is_none() {
            return Err(ITEM_MISSING);
        }

        self.repository.list_item_movements(item_id).await
    }

    pub(crate) async fn recover_analysis(&self) -> AppResult<()> {
        self.codex_item_analyzer.recover().await
    }

    pub(crate) fn cancel_analysis_for_shutdown(&self) {
        self.codex_item_analyzer.cancel_for_shutdown();
    }

    pub async fn codex_item_analysis_status(&self) -> AppResult<String> {
        self.codex_item_analyzer.check_ready().await
    }

    pub fn item_suggestion_format(&self) -> &'static str {
        EXTERNAL_ITEM_SUGGESTION_FORMAT
    }

    pub fn item_suggestion_bootstrap_prompt(&self) -> &'static str {
        EXTERNAL_ITEM_SUGGESTION_BOOTSTRAP_PROMPT
    }

    pub fn import_external_item_suggestion(
        &self,
        raw_content: &str,
    ) -> AppResult<ItemPhotoAnalysisSuggestion> {
        let json_payload = extract_pasted_json(raw_content)?;
        let envelope: ImportedItemSuggestionEnvelope =
            serde_json::from_str(&json_payload).map_err(invalid_item_suggestion_json_error)?;

        if envelope.format != EXTERNAL_ITEM_SUGGESTION_FORMAT {
            return Err(AppError::invalid_argument(format!(
                "item suggestion format must be `{}`",
                EXTERNAL_ITEM_SUGGESTION_FORMAT
            )));
        }

        if envelope.suggestion.summary.trim().is_empty() {
            return Err(AppError::invalid_argument(
                "item suggestion summary must be a non-empty string",
            ));
        }

        normalize_suggestion_dates(
            ItemPhotoAnalysisSuggestion {
                name: envelope.suggestion.name,
                category: envelope.suggestion.category,
                subcategory: envelope.suggestion.subcategory,
                brand: envelope.suggestion.brand,
                size: envelope.suggestion.size,
                color_primary: envelope.suggestion.color_primary,
                color_secondary: envelope.suggestion.color_secondary,
                material: envelope.suggestion.material,
                season: envelope.suggestion.season,
                usage_contexts: envelope.suggestion.usage_contexts,
                formality: envelope.suggestion.formality,
                status: envelope.suggestion.status,
                lifecycle_state: envelope.suggestion.lifecycle_state,
                remembered_last_used: envelope.suggestion.remembered_last_used,
                recorded_use_dates: envelope.suggestion.recorded_use_dates,
                production_date: envelope.suggestion.production_date,
                acquired_on: envelope.suggestion.acquired_on,
                purchase_price: envelope.suggestion.purchase_price,
                acquisition_source: envelope.suggestion.acquisition_source,
                provenance_type: envelope.suggestion.provenance_type,
                care_instructions: envelope.suggestion.care_instructions,
                last_cleaned_on: envelope.suggestion.last_cleaned_on,
                last_repaired_on: envelope.suggestion.last_repaired_on,
                needs_repair: envelope.suggestion.needs_repair,
                condition_level: envelope.suggestion.condition_level,
                condition_issues: envelope.suggestion.condition_issues,
                fit_notes: envelope.suggestion.fit_notes,
                alteration_notes: envelope.suggestion.alteration_notes,
                notes: envelope.suggestion.notes,
                summary: envelope.suggestion.summary,
                warnings: envelope.suggestion.warnings,
            }
            .normalized(),
        )
    }

    pub async fn create_location(&self, input: NewLocation) -> AppResult<Location> {
        let normalized = NewLocation {
            name: require_name("name", "location name", input.name)?,
            location_type: require_name("location_type", "location type", input.location_type)?,
            parent_id: optional_reference("parent_id", input.parent_id)?,
            notes: normalize_optional(input.notes),
        };

        let mut connection = self.repository.connect().await?;
        let mut transaction =
            SqliteWardrobeRepository::begin_wardrobe_write(&mut connection).await?;
        if let Some(parent_id) = &normalized.parent_id {
            validate_reference(&mut transaction, ReferenceKind::Location, parent_id).await?;
        }
        let location = SqliteWardrobeRepository::create_location_on(
            &mut transaction,
            &generate_id("location"),
            &normalized,
        )
        .await?;
        SqliteWardrobeRepository::commit_wardrobe_transaction(transaction).await?;
        audit(
            "location.create",
            serde_json::json!({
                "location_id": location.id,
                "name": location.name,
                "location_type": location.location_type,
                "parent_id": location.parent_id,
            }),
        );
        Ok(location)
    }

    pub async fn list_locations(&self) -> AppResult<Vec<Location>> {
        self.repository.list_locations().await
    }

    pub async fn get_location(&self, id: &str) -> AppResult<Option<Location>> {
        let location_id = reference_field("location_id", id)?;
        self.repository.get_location(location_id).await
    }

    pub async fn register_physical_tag(&self, input: NewPhysicalTag) -> AppResult<PhysicalTag> {
        let tag_type = normalize_tag_type(&input.tag_type)?;
        let external_identifier =
            reference_field("external_identifier", &input.external_identifier)?.to_owned();
        let bound_entity_type = normalize_bound_entity_type(&input.bound_entity_type)?;
        let bound_entity_id =
            reference_field("bound_entity_id", &input.bound_entity_id)?.to_owned();

        let normalized = NewPhysicalTag {
            tag_type,
            external_identifier,
            label: normalize_optional(input.label),
            bound_entity_type,
            bound_entity_id,
            notes: normalize_optional(input.notes),
        };

        let mut connection = self.repository.connect().await?;
        let mut transaction =
            SqliteWardrobeRepository::begin_wardrobe_write(&mut connection).await?;
        validate_binding(
            &mut transaction,
            &normalized.bound_entity_type,
            &normalized.bound_entity_id,
        )
        .await?;
        let tag = SqliteWardrobeRepository::create_physical_tag_on(
            &mut transaction,
            &generate_id("tag"),
            &normalized,
        )
        .await?;
        SqliteWardrobeRepository::commit_wardrobe_transaction(transaction).await?;
        audit(
            "tag.create",
            serde_json::json!({
                "tag_id": tag.id,
                "tag_type": tag.tag_type,
                "bound_entity_type": tag.bound_entity_type,
                "bound_entity_id": tag.bound_entity_id,
            }),
        );
        Ok(tag)
    }

    pub async fn list_physical_tags(&self) -> AppResult<Vec<PhysicalTag>> {
        self.repository.list_physical_tags().await
    }

    pub async fn get_physical_tag(&self, id: &str) -> AppResult<Option<PhysicalTag>> {
        let tag_id = reference_field("tag_id", id)?;
        self.repository.get_physical_tag(tag_id).await
    }

    pub async fn update_physical_tag(
        &self,
        tag_id: &str,
        input: UpdatePhysicalTagInput,
    ) -> AppResult<PhysicalTag> {
        self.patch_physical_tag(
            tag_id,
            crate::domain::patch::PatchPhysicalTagRequest {
                tag_type: Some(input.tag_type),
                external_identifier: Some(input.external_identifier),
                label: input.label.map_or(
                    crate::domain::patch::Change::Clear,
                    crate::domain::patch::Change::Set,
                ),
                bound_entity_type: Some(input.bound_entity_type),
                bound_entity_id: Some(input.bound_entity_id),
                notes: input.notes.map_or(
                    crate::domain::patch::Change::Clear,
                    crate::domain::patch::Change::Set,
                ),
            },
        )
        .await
    }

    pub async fn delete_physical_tag(&self, tag_id: &str) -> AppResult<()> {
        let tag_id = reference_field("tag_id", tag_id)?;
        if !self.repository.delete_physical_tag(tag_id).await? {
            return Err(TAG_MISSING);
        }
        audit(
            "tag.delete",
            serde_json::json!({
                "tag_id": tag_id,
            }),
        );
        Ok(())
    }

    pub async fn resolve_physical_tag(
        &self,
        input: ResolvePhysicalTagInput,
    ) -> AppResult<Option<ResolvedPhysicalTag>> {
        let normalized = ResolvePhysicalTagInput {
            tag_type: normalize_tag_type(&input.tag_type)?,
            external_identifier: reference_field(
                "external_identifier",
                &input.external_identifier,
            )?
            .to_owned(),
        };

        let mut connection = self.repository.connect().await?;
        let mut transaction =
            SqliteWardrobeRepository::begin_wardrobe_read(&mut connection).await?;
        let resolved =
            SqliteWardrobeRepository::resolve_physical_tag_on(&mut transaction, &normalized)
                .await?;
        if let Some(tag) = resolved
            .as_ref()
            .filter(|resolved| resolved.entity_name.is_none())
        {
            validate_binding(
                &mut transaction,
                &tag.tag.bound_entity_type,
                &tag.tag.bound_entity_id,
            )
            .await?;
        }
        SqliteWardrobeRepository::commit_wardrobe_transaction(transaction).await?;
        if let Some(resolved_tag) = resolved.as_ref() {
            audit(
                "tag.resolve",
                serde_json::json!({
                    "tag_id": resolved_tag.tag.id,
                    "tag_type": resolved_tag.tag.tag_type,
                    "bound_entity_type": resolved_tag.tag.bound_entity_type,
                    "bound_entity_id": resolved_tag.tag.bound_entity_id,
                }),
            );
        }
        Ok(resolved)
    }

    pub async fn create_pairing_approval(
        &self,
        input: NewPairingApproval,
    ) -> AppResult<PairingApproval> {
        let mut random = [0u8; 12];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| AppError::config("operating system randomness is unavailable"))?;
        let pairing_code: String = random
            .iter()
            .map(|byte| CROCKFORD_BASE32[usize::from(byte & 0x1f)] as char)
            .collect();
        let pairing_code_sha256 = Sha256::digest(pairing_code.as_bytes());
        let mut approval = self
            .repository
            .create_pairing_approval(
                &generate_id("pairing"),
                pairing_code_sha256.as_slice(),
                input.requested_device_name.as_deref(),
            )
            .await?;
        approval.pairing_code = pairing_code;
        audit(
            "pairing.approval.create",
            serde_json::json!({
                "approval_id": approval.id,
                "requested_device_name": approval.requested_device_name,
                "status": approval.status,
                "expires_at": approval.expires_at,
            }),
        );
        Ok(approval)
    }

    pub async fn list_pairing_approvals(&self) -> AppResult<Vec<PairingApproval>> {
        self.repository.list_pairing_approvals().await
    }

    pub async fn complete_pairing(
        &self,
        input: CompletePairingInput,
    ) -> AppResult<TrustedDeviceBundle> {
        let pairing_code = input.pairing_code.trim().to_ascii_uppercase();
        if pairing_code.len() != 12
            || !pairing_code
                .bytes()
                .all(|byte| CROCKFORD_BASE32.contains(&byte))
        {
            return Err(AppError::PairingInvalid);
        }
        let display_name = require_name("display_name", "device display name", input.display_name)?;

        let pairing_code_sha256 = Sha256::digest(pairing_code.as_bytes());
        if !self
            .repository
            .is_pairing_approval_pending(pairing_code_sha256.as_slice())
            .await?
        {
            return Err(AppError::PairingInvalid);
        }
        let device_id = generate_id("device");
        let issued = self
            .trusted_device_authority
            .issue_device_certificate(&display_name)?;
        let (approval, device) = self
            .repository
            .consume_pairing_approval_and_create_device(
                pairing_code_sha256.as_slice(),
                &device_id,
                &display_name,
                &issued.certificate_pem,
                &issued.certificate_fingerprint_sha256,
            )
            .await?
            .ok_or(AppError::PairingInvalid)?;

        let bundle = TrustedDeviceBundle {
            device,
            certificate_pem: issued.certificate_pem,
            private_key_pem: issued.private_key_pem,
            ca_certificate_pem: issued.ca_certificate_pem,
        };
        audit(
            "pairing.complete",
            serde_json::json!({
                "approval_id": approval.id,
                "device_id": bundle.device.id,
                "display_name": bundle.device.display_name,
                "certificate_fingerprint_sha256": bundle.device.certificate_fingerprint_sha256,
            }),
        );
        Ok(bundle)
    }

    pub async fn list_trusted_devices(&self) -> AppResult<Vec<TrustedDevice>> {
        self.repository.list_trusted_devices().await
    }

    pub async fn get_trusted_device(&self, device_id: &str) -> AppResult<Option<TrustedDevice>> {
        let device_id = require_identifier("device id", device_id)?;
        self.repository.get_trusted_device(device_id).await
    }

    pub async fn list_device_sessions(&self) -> AppResult<Vec<DeviceSession>> {
        self.repository.expire_stale_sessions().await?;
        self.repository.list_device_sessions().await
    }

    pub async fn create_trip(&self, input: NewTrip) -> AppResult<Trip> {
        let normalized = NewTrip {
            name: require_name("name", "trip name", input.name)?,
            destination: normalize_optional(input.destination),
            start_date: normalize_date_optional("start_date", input.start_date)?,
            end_date: normalize_date_optional("end_date", input.end_date)?,
            trip_type: normalize_optional(input.trip_type),
            luggage_type: normalize_optional(input.luggage_type),
            notes: normalize_optional(input.notes),
        };

        validate_trip_date_order(
            normalized.start_date.as_deref(),
            normalized.end_date.as_deref(),
        )?;

        let trip = self
            .repository
            .create_trip(&generate_id("trip"), &normalized)
            .await?;
        audit(
            "trip.create",
            serde_json::json!({
                "trip_id": trip.id,
                "name": trip.name,
                "destination": trip.destination,
            }),
        );
        Ok(trip)
    }

    pub async fn list_trips(&self) -> AppResult<Vec<Trip>> {
        self.repository.list_trips().await
    }

    pub async fn get_trip(&self, id: &str) -> AppResult<Option<Trip>> {
        let trip_id = reference_field("trip_id", id)?;
        self.repository.get_trip(trip_id).await
    }

    pub async fn update_trip(&self, trip_id: &str, input: UpdateTripInput) -> AppResult<Trip> {
        use crate::domain::patch::{Change, PatchTripRequest};
        self.patch_trip(
            trip_id,
            PatchTripRequest {
                name: Some(input.name),
                destination: input.destination.map_or(Change::Clear, Change::Set),
                start_date: input.start_date.map_or(Change::Clear, Change::Set),
                end_date: input.end_date.map_or(Change::Clear, Change::Set),
                trip_type: input.trip_type.map_or(Change::Clear, Change::Set),
                luggage_type: input.luggage_type.map_or(Change::Clear, Change::Set),
                notes: input.notes.map_or(Change::Clear, Change::Set),
            },
        )
        .await
    }

    pub async fn add_trip_item(&self, trip_id: &str, input: NewTripItem) -> AppResult<TripItem> {
        let trip_id = reference_field("trip_id", trip_id)?;
        let item_id = reference_field("item_id", &input.item_id)?.to_owned();
        let normalized = NewTripItem {
            item_id,
            planned_day: normalize_optional(input.planned_day),
            status: normalize_optional(input.status),
            notes: normalize_optional(input.notes),
        };

        let mut connection = self.repository.connect().await?;
        let mut transaction =
            SqliteWardrobeRepository::begin_wardrobe_write(&mut connection).await?;
        if SqliteWardrobeRepository::get_trip_on(&mut transaction, trip_id)
            .await?
            .is_none()
        {
            return Err(TRIP_MISSING);
        }
        validate_reference(&mut transaction, ReferenceKind::Item, &normalized.item_id).await?;
        let trip_item = SqliteWardrobeRepository::add_trip_item_on(
            &mut transaction,
            &generate_id("trip-item"),
            trip_id,
            &normalized,
        )
        .await?;
        SqliteWardrobeRepository::commit_wardrobe_transaction(transaction).await?;
        audit(
            "trip_item.add",
            serde_json::json!({
                "trip_id": trip_item.trip_id,
                "trip_item_id": trip_item.id,
                "item_id": trip_item.item_id,
                "status": trip_item.status,
            }),
        );
        Ok(trip_item)
    }

    pub async fn list_trip_items(&self, trip_id: &str) -> AppResult<Vec<TripItem>> {
        let trip_id = reference_field("trip_id", trip_id)?;
        if self.repository.get_trip(trip_id).await?.is_none() {
            return Err(TRIP_MISSING);
        }

        self.repository.list_trip_items(trip_id).await
    }

    pub async fn update_trip_item(
        &self,
        trip_id: &str,
        trip_item_id: &str,
        input: UpdateTripItemInput,
    ) -> AppResult<TripItem> {
        use crate::domain::patch::{Change, PatchTripItemRequest};
        self.patch_trip_item(
            trip_id,
            trip_item_id,
            PatchTripItemRequest {
                planned_day: input.planned_day.map_or(Change::Clear, Change::Set),
                status: input.status.map_or(Change::Clear, Change::Set),
                notes: input.notes.map_or(Change::Clear, Change::Set),
            },
        )
        .await
    }

    pub async fn remove_trip_item(&self, trip_id: &str, trip_item_id: &str) -> AppResult<()> {
        let trip_id = reference_field("trip_id", trip_id)?;
        let trip_item_id = reference_field("trip_item_id", trip_item_id)?;
        let mut connection = self.repository.connect().await?;
        let mut transaction =
            SqliteWardrobeRepository::begin_wardrobe_write(&mut connection).await?;
        if !SqliteWardrobeRepository::delete_trip_item_on(&mut transaction, trip_id, trip_item_id)
            .await?
        {
            return Err(references::missing_trip_item(&mut transaction, trip_id).await?);
        }
        SqliteWardrobeRepository::commit_wardrobe_transaction(transaction).await?;
        audit(
            "trip_item.delete",
            serde_json::json!({
                "trip_id": trip_id,
                "trip_item_id": trip_item_id,
            }),
        );
        Ok(())
    }
}

fn audit(event: &str, fields: serde_json::Value) {
    log_audit(event, fields);
}

fn require_name(field: &'static str, label: &str, value: String) -> AppResult<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(AppError::invalid_field(
            field,
            format!("{label} cannot be empty"),
        ))
    } else {
        Ok(trimmed.to_string())
    }
}

fn require_identifier<'a>(field: &str, value: &'a str) -> AppResult<&'a str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(AppError::invalid_argument(format!(
            "{field} cannot be empty"
        )))
    } else {
        Ok(trimmed)
    }
}

fn extract_pasted_json(raw_content: &str) -> AppResult<String> {
    let trimmed = raw_content.trim();
    if trimmed.is_empty() {
        return Err(AppError::invalid_argument(
            "item suggestion content must not be empty",
        ));
    }

    if let Some(code_block) = extract_first_code_block(trimmed) {
        let normalized = normalize_pasted_json_text(&code_block);
        if normalized.is_empty() {
            return Err(AppError::invalid_argument(
                "item suggestion JSON block must not be empty",
            ));
        }
        return Ok(normalized);
    }

    Ok(normalize_pasted_json_text(trimmed))
}

fn extract_first_code_block(raw_content: &str) -> Option<String> {
    let mut inside_block = false;
    let mut lines = Vec::new();

    for line in raw_content.lines() {
        let trimmed = line.trim();
        if !inside_block {
            if trimmed.starts_with("```") {
                inside_block = true;
            }
            continue;
        }

        if trimmed == "```" {
            return Some(lines.join("\n"));
        }

        lines.push(line);
    }

    None
}

fn normalize_pasted_json_text(raw_content: &str) -> String {
    raw_content
        .replace(['\u{201C}', '\u{201D}'], "\"")
        .replace('\u{00A0}', " ")
        .replace(['\u{200B}', '\u{200C}', '\u{200D}'], "")
        .trim()
        .to_string()
}

fn invalid_item_suggestion_json_error(error: serde_json::Error) -> AppError {
    let raw_message = error.to_string();
    let guidance = if raw_message.contains("key must be a string") {
        "Paste the exact `MWH_ITEM_SUGGESTION_V1` JSON with double-quoted keys and values, not a JavaScript or Python-style object."
    } else if raw_message.contains("expected value") {
        "Paste the JSON block itself, not surrounding commentary or an empty response."
    } else {
        "Paste the exact `MWH_ITEM_SUGGESTION_V1` JSON block from ChatGPT."
    };

    AppError::invalid_argument(format!(
        "item suggestion must be valid JSON matching `{}`. {} Parser detail: {}",
        EXTERNAL_ITEM_SUGGESTION_FORMAT, guidance, raw_message
    ))
}

fn normalize_usage_contexts(
    values: Vec<String>,
    legacy_season: Option<String>,
) -> AppResult<Vec<String>> {
    let mut normalized = normalize_string_list(values)
        .into_iter()
        .map(|value| value.to_lowercase())
        .collect::<Vec<_>>();

    if normalized.is_empty()
        && let Some(season) = normalize_optional(legacy_season)
    {
        normalized.push(season.to_lowercase());
    }

    validate_usage_context_count(&normalized)?;
    Ok(normalized)
}

fn validate_usage_context_count(contexts: &[String]) -> AppResult<()> {
    if contexts.len() > 24 {
        return Err(AppError::invalid_field(
            "usage_contexts",
            "usage contexts are limited to 24 values per item",
        ));
    }
    Ok(())
}

fn derive_primary_season(usage_contexts: &[String]) -> Option<String> {
    for &season in SEASONS {
        if usage_contexts.iter().any(|value| value == season) {
            return Some(season.to_string());
        }
    }
    None
}

fn normalize_price_optional(value: Option<f64>) -> AppResult<Option<f64>> {
    match value {
        Some(value) if !value.is_finite() => Err(AppError::invalid_field(
            "purchase_price",
            "purchase price must be a finite number",
        )),
        Some(value) if value < 0.0 => Err(AppError::invalid_field(
            "purchase_price",
            "purchase price cannot be negative",
        )),
        Some(value) => Ok(Some(value)),
        None => Ok(None),
    }
}

fn normalize_lifecycle_state(value: Option<String>) -> AppResult<Option<String>> {
    normalize_choice(
        "lifecycle_state",
        value,
        &[
            "active", "archive", "for-sale", "donate", "repair", "lent-out",
        ],
    )
}

fn normalize_provenance_type(value: Option<String>) -> AppResult<Option<String>> {
    normalize_choice(
        "provenance_type",
        value,
        &["bought-new", "second-hand", "gifted", "handmade", "other"],
    )
}

fn normalize_condition_level(value: Option<String>) -> AppResult<Option<String>> {
    normalize_choice(
        "condition_level",
        value,
        &["excellent", "good", "fair", "poor"],
    )
}

fn normalize_choice(
    field: &'static str,
    value: Option<String>,
    allowed: &[&str],
) -> AppResult<Option<String>> {
    let Some(value) = normalize_optional(value) else {
        return Ok(None);
    };

    let lowered = value.to_lowercase();
    if allowed.iter().any(|allowed| *allowed == lowered) {
        Ok(Some(lowered))
    } else {
        Err(AppError::invalid_field(
            field,
            format!(
                "{} must be one of: {}",
                field.replace('_', " "),
                allowed.join(", ")
            ),
        ))
    }
}

fn normalize_string_list(values: Vec<String>) -> Vec<String> {
    let mut normalized = Vec::new();
    for value in values {
        let Some(value) = normalize_optional(Some(value)) else {
            continue;
        };
        if !normalized.iter().any(|existing| existing == &value) {
            normalized.push(value);
        }
    }
    normalized
}

fn normalize_optional(value: Option<String>) -> Option<String> {
    value.and_then(|inner| {
        let trimmed = inner.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

fn normalize_tag_type(value: &str) -> AppResult<String> {
    let normalized = reference_field("tag_type", value)?.to_lowercase();
    match normalized.as_str() {
        "nfc" | "qr" | "barcode" | "other" => Ok(normalized),
        _ => Err(AppError::invalid_field("tag_type", "Unsupported tag type.")),
    }
}

fn normalize_bound_entity_type(value: &str) -> AppResult<String> {
    let normalized = reference_field("bound_entity_type", value)?.to_lowercase();
    match normalized.as_str() {
        "item" | "location" => Ok(normalized),
        _ => Err(AppError::invalid_field(
            "bound_entity_type",
            "Unsupported bound entity type.",
        )),
    }
}

fn generate_id(prefix: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);

    format!("{prefix}-{millis}-{counter}")
}

#[cfg(test)]
mod tests {
    use crate::domain::OpenDeviceSessionRequest;
    use crate::error::SecurityError;
    use std::env;
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    #[cfg(unix)]
    use std::path::Path;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use crate::app::{AppLayout, init_app, open_context};
    use crate::config::{AppConfig, DEFAULT_HOST, DEFAULT_PORT};
    #[cfg(unix)]
    use crate::domain::AnalyzeItemPhotoInput;
    use crate::domain::{
        ItemFilter, MoveItemInput, NewItem, NewItemMediaInput, NewLocation, NewPhysicalTag,
        NewTrip, NewTripItem, ResolvePhysicalTagInput, UpdateItemInput, UpdateTripInput,
        UpdateTripItemInput,
    };
    #[cfg(unix)]
    use crate::infra::{CodexItemAnalyzer, MediaStorage, TrustedDeviceAuthority};
    use crate::repositories::SqliteWardrobeRepository;

    use super::*;

    fn blank_new_item(name: &str) -> NewItem {
        NewItem {
            name: name.to_string(),
            category: None,
            subcategory: None,
            brand: None,
            size: None,
            color_primary: None,
            color_secondary: None,
            material: None,
            season: None,
            usage_contexts: Vec::new(),
            formality: None,
            status: None,
            lifecycle_state: None,
            current_location_id: None,
            remembered_last_used: None,
            recorded_use_dates: Vec::new(),
            production_date: None,
            acquired_on: None,
            purchase_price: None,
            acquisition_source: None,
            provenance_type: None,
            care_instructions: None,
            last_cleaned_on: None,
            last_repaired_on: None,
            needs_repair: false,
            condition_level: None,
            condition_issues: Vec::new(),
            fit_notes: None,
            alteration_notes: None,
            notes: None,
        }
    }

    fn blank_update_item(name: &str) -> UpdateItemInput {
        UpdateItemInput {
            name: name.to_string(),
            category: None,
            subcategory: None,
            brand: None,
            size: None,
            color_primary: None,
            color_secondary: None,
            material: None,
            season: None,
            usage_contexts: Vec::new(),
            formality: None,
            status: None,
            lifecycle_state: None,
            current_location_id: None,
            remembered_last_used: None,
            recorded_use_dates: Vec::new(),
            production_date: None,
            acquired_on: None,
            purchase_price: None,
            acquisition_source: None,
            provenance_type: None,
            care_instructions: None,
            last_cleaned_on: None,
            last_repaired_on: None,
            needs_repair: false,
            condition_level: None,
            condition_issues: Vec::new(),
            fit_notes: None,
            alteration_notes: None,
            notes: None,
        }
    }

    #[tokio::test]
    async fn health_starts_with_zero_counts() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let health = service.health().await.expect("health should load");

        assert_eq!(health.item_count, 0);
        assert_eq!(health.location_count, 0);
        assert_eq!(health.trip_count, 0);
    }

    #[tokio::test]
    async fn create_and_fetch_item() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let item = service
            .create_item(NewItem {
                name: " Linen Shirt ".to_string(),
                category: Some("Tops".to_string()),
                subcategory: Some("Shirts".to_string()),
                brand: Some("Example".to_string()),
                size: Some("M".to_string()),
                color_primary: Some("White".to_string()),
                color_secondary: None,
                material: Some("Linen".to_string()),
                season: Some("Summer".to_string()),
                usage_contexts: vec!["summer".to_string(), "tennis".to_string()],
                formality: Some("Smart casual".to_string()),
                status: Some("active".to_string()),
                lifecycle_state: Some("active".to_string()),
                current_location_id: None,
                remembered_last_used: Some("last spring".to_string()),
                recorded_use_dates: vec!["2026-05-01".to_string(), "2026-05-09".to_string()],
                production_date: Some("2024".to_string()),
                acquired_on: Some("2025-03-10".to_string()),
                purchase_price: Some(120.0),
                acquisition_source: Some("Milan boutique".to_string()),
                provenance_type: Some("bought-new".to_string()),
                care_instructions: Some("Cold wash".to_string()),
                last_cleaned_on: Some("2026-05-10".to_string()),
                last_repaired_on: None,
                needs_repair: false,
                condition_level: Some("good".to_string()),
                condition_issues: vec!["slight fading".to_string()],
                fit_notes: Some("Relaxed fit".to_string()),
                alteration_notes: Some("Sleeves shortened".to_string()),
                notes: Some("Favorite".to_string()),
            })
            .await
            .expect("create item");

        assert_eq!(item.name, "Linen Shirt");

        let fetched = service
            .get_item(&item.id)
            .await
            .expect("get item")
            .expect("item should exist");

        assert_eq!(fetched.id, item.id);
        assert_eq!(fetched.usage_contexts, vec!["summer", "tennis"]);
        assert_eq!(fetched.last_used_on.as_deref(), Some("2026-05-09"));
        assert_eq!(fetched.wear_count, 2);
        assert_eq!(fetched.cost_per_wear, Some(60.0));
        assert_eq!(fetched.provenance_type.as_deref(), Some("bought-new"));
        assert_eq!(fetched.condition_issues, vec!["slight fading"]);
        assert_eq!(service.list_items().await.expect("list items").len(), 1);
    }

    #[tokio::test]
    async fn create_and_fetch_location() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let location = service
            .create_location(NewLocation {
                name: " Bedroom Closet ".to_string(),
                location_type: "Closet".to_string(),
                parent_id: None,
                notes: Some("Primary wardrobe".to_string()),
            })
            .await
            .expect("create location");

        assert_eq!(location.name, "Bedroom Closet");
        assert_eq!(
            service
                .get_location(&location.id)
                .await
                .expect("get location")
                .expect("location should exist")
                .id,
            location.id
        );
    }

    #[tokio::test]
    async fn create_and_fetch_trip() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let trip = service
            .create_trip(NewTrip {
                name: " Venice Weekend ".to_string(),
                destination: Some("Venice".to_string()),
                start_date: Some("2026-06-01".to_string()),
                end_date: Some("2026-06-03".to_string()),
                trip_type: Some("leisure".to_string()),
                luggage_type: Some("carry-on".to_string()),
                notes: Some("Two nights".to_string()),
            })
            .await
            .expect("create trip");

        assert_eq!(trip.name, "Venice Weekend");
        assert_eq!(
            service
                .get_trip(&trip.id)
                .await
                .expect("get trip")
                .expect("trip should exist")
                .id,
            trip.id
        );
    }

    #[tokio::test]
    async fn rejects_empty_names() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let error = service
            .create_item(NewItem {
                name: "   ".to_string(),
                category: None,
                subcategory: None,
                brand: None,
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: None,
                formality: None,
                status: None,
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect_err("empty item name should fail");

        assert!(matches!(
            error,
            AppError::InvalidField { ref field, .. } if field == "name"
        ));
    }

    #[tokio::test]
    async fn move_item_records_movement_and_updates_location() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let location = service
            .create_location(NewLocation {
                name: "Guest Room Closet".to_string(),
                location_type: "Closet".to_string(),
                parent_id: None,
                notes: None,
            })
            .await
            .expect("create location");
        let item = service
            .create_item(NewItem {
                name: "Rain Jacket".to_string(),
                category: None,
                subcategory: None,
                brand: None,
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: None,
                formality: None,
                status: None,
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create item");

        let result = service
            .move_item(
                &item.id,
                MoveItemInput {
                    to_location_id: Some(location.id.clone()),
                    reason: Some("seasonal rotation".to_string()),
                    notes: None,
                },
            )
            .await
            .expect("move item");

        assert_eq!(result.item.current_location_id, Some(location.id.clone()));
        assert_eq!(result.movement.to_location_id, Some(location.id));
        assert_eq!(
            service
                .get_item_movements(&item.id)
                .await
                .expect("movements")
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn add_and_list_trip_items() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let item = service
            .create_item(NewItem {
                name: "Merino Tee".to_string(),
                category: None,
                subcategory: None,
                brand: None,
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: None,
                formality: None,
                status: None,
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create item");
        let trip = service
            .create_trip(NewTrip {
                name: "Turin Overnight".to_string(),
                destination: None,
                start_date: None,
                end_date: None,
                trip_type: None,
                luggage_type: None,
                notes: None,
            })
            .await
            .expect("create trip");

        let trip_item = service
            .add_trip_item(
                &trip.id,
                NewTripItem {
                    item_id: item.id.clone(),
                    planned_day: Some("day-1".to_string()),
                    status: Some("planned".to_string()),
                    notes: None,
                },
            )
            .await
            .expect("add trip item");

        let trip_items = service
            .list_trip_items(&trip.id)
            .await
            .expect("list trip items");

        assert_eq!(trip_items.len(), 1);
        assert_eq!(trip_items[0].id, trip_item.id);
        assert_eq!(trip_items[0].item_name.as_deref(), Some("Merino Tee"));
    }

    #[tokio::test]
    async fn update_trip_rewrites_core_fields() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let trip = service
            .create_trip(NewTrip {
                name: "Lake Weekend".to_string(),
                destination: None,
                start_date: None,
                end_date: None,
                trip_type: None,
                luggage_type: None,
                notes: None,
            })
            .await
            .expect("create trip");

        let updated = service
            .update_trip(
                &trip.id,
                UpdateTripInput {
                    name: "Lake Weekend Updated".to_string(),
                    destination: Some("Como".to_string()),
                    start_date: Some("2026-06-10".to_string()),
                    end_date: Some("2026-06-12".to_string()),
                    trip_type: Some("leisure".to_string()),
                    luggage_type: Some("duffel".to_string()),
                    notes: Some("Bring rain shell".to_string()),
                },
            )
            .await
            .expect("update trip");

        assert_eq!(updated.name, "Lake Weekend Updated");
        assert_eq!(updated.destination.as_deref(), Some("Como"));
        assert_eq!(updated.luggage_type.as_deref(), Some("duffel"));
    }

    #[tokio::test]
    async fn update_and_remove_trip_items() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let item = service
            .create_item(NewItem {
                name: "Packing Tee".to_string(),
                category: None,
                subcategory: None,
                brand: None,
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: None,
                formality: None,
                status: None,
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create item");
        let trip = service
            .create_trip(NewTrip {
                name: "Rome Overnight".to_string(),
                destination: None,
                start_date: None,
                end_date: None,
                trip_type: None,
                luggage_type: None,
                notes: None,
            })
            .await
            .expect("create trip");
        let trip_item = service
            .add_trip_item(
                &trip.id,
                NewTripItem {
                    item_id: item.id,
                    planned_day: Some("day-1".to_string()),
                    status: Some("planned".to_string()),
                    notes: None,
                },
            )
            .await
            .expect("add trip item");

        let updated = service
            .update_trip_item(
                &trip.id,
                &trip_item.id,
                UpdateTripItemInput {
                    planned_day: Some("day-2".to_string()),
                    status: Some("packed".to_string()),
                    notes: Some("Placed near zipper pouch".to_string()),
                },
            )
            .await
            .expect("update trip item");

        assert_eq!(updated.status.as_deref(), Some("packed"));
        assert_eq!(updated.planned_day.as_deref(), Some("day-2"));

        service
            .remove_trip_item(&trip.id, &trip_item.id)
            .await
            .expect("remove trip item");

        assert!(
            service
                .list_trip_items(&trip.id)
                .await
                .expect("list trip items")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn update_item_rewrites_structured_fields() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let item = service
            .create_item(NewItem {
                name: "Cotton Shirt".to_string(),
                category: Some("Tops".to_string()),
                subcategory: None,
                brand: None,
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: None,
                formality: None,
                status: None,
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create item");

        let updated = service
            .update_item(
                &item.id,
                UpdateItemInput {
                    name: "Travel Shirt".to_string(),
                    category: Some("Travel".to_string()),
                    subcategory: Some("Shirt".to_string()),
                    brand: Some("Example".to_string()),
                    size: Some("M".to_string()),
                    color_primary: Some("Blue".to_string()),
                    color_secondary: None,
                    material: Some("Cotton".to_string()),
                    season: Some("Spring".to_string()),
                    formality: Some("Casual".to_string()),
                    status: Some("ready".to_string()),
                    current_location_id: None,
                    notes: Some("Packed often".to_string()),
                    ..blank_update_item("")
                },
            )
            .await
            .expect("update item");

        assert_eq!(updated.name, "Travel Shirt");
        assert_eq!(updated.brand.as_deref(), Some("Example"));
        assert_eq!(updated.status.as_deref(), Some("ready"));
    }

    async fn stage_media_fixture(
        service: &WardrobeService,
        item_id: &str,
        filename: &str,
    ) -> crate::infra::media_storage::StagedMediaFile {
        let mut upload = service
            .media_storage
            .begin_upload(item_id, Some(filename), None)
            .await
            .unwrap();
        upload
            .write_chunk(include_bytes!("../../tests/fixtures/media/swatch.png"))
            .await
            .unwrap();
        upload.finish().await.unwrap()
    }

    #[tokio::test]
    async fn media_batch_commits_all_files_with_one_caption_and_verified_downloads() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let item = service
            .create_item(blank_new_item("Media fixture"))
            .await
            .unwrap();
        let files = vec![
            stage_media_fixture(&service, &item.id, "first.jpg").await,
            stage_media_fixture(&service, &item.id, "second.png").await,
        ];
        let private_path = files[0].relative_file_path.clone();
        assert!(matches!(
            service.open_verified_media(&private_path).await,
            Err(AppError::NotFound {
                code: "ITEM_MEDIA_NOT_FOUND",
                ..
            })
        ));
        let saved = service
            .attach_staged_media(&item.id, files, Some("  Shared caption  ".into()))
            .await
            .unwrap();
        assert_eq!(saved.caption.as_deref(), Some("Shared caption"));
        let entries = service.list_item_media(&item.id).await.unwrap();
        assert_eq!(entries.len(), 2);
        for (index, entry) in entries.iter().enumerate() {
            assert_eq!(entry.sort_order, index as i64);
            assert_eq!(entry.caption.as_deref(), Some("Shared caption"));
            assert!(entry.relative_file_path.ends_with(".png"));
            assert_eq!(entry.mime_type, "image/png");
            let inspected = service
                .open_verified_media(&entry.relative_file_path)
                .await
                .unwrap();
            assert_eq!(inspected.format.mime_type(), "image/png");
            assert_eq!(inspected.file_size_bytes as i64, entry.file_size_bytes);
        }
        let mut listing = service.item_media_listing(&item.id).await.unwrap();
        let later = stage_media_fixture(&service, &item.id, "later.png").await;
        service
            .attach_staged_media(&item.id, vec![later], None)
            .await
            .unwrap();
        for entry in &entries {
            assert_eq!(listing.next().await.unwrap().as_ref(), Some(entry));
        }
        assert!(listing.next().await.unwrap().is_none());
        drop(listing);

        let orphan = format!("media/items/{}/fixture-orphan.png", item.id);
        crate::infra::private_fs::write_new(
            &sandbox.data_dir.join(&orphan),
            include_bytes!("../../tests/fixtures/media/swatch.png"),
        )
        .unwrap();
        assert!(matches!(
            service.open_verified_media(&orphan).await,
            Err(AppError::NotFound {
                code: "ITEM_MEDIA_NOT_FOUND",
                ..
            })
        ));
        fs::write(
            sandbox.data_dir.join(&private_path),
            b"unrecognized fixture data",
        )
        .unwrap();
        assert!(matches!(
            service.open_verified_media(&private_path).await,
            Err(AppError::Media(crate::error::MediaError::UnsupportedType))
        ));
    }

    #[tokio::test]
    async fn media_batch_rolls_back_after_publication_or_database_commit_failure() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let item = service
            .create_item(blank_new_item("Media fixture"))
            .await
            .unwrap();
        let first = stage_media_fixture(&service, &item.id, "first.png").await;
        let second = stage_media_fixture(&service, &item.id, "second.png").await;
        let first_path = sandbox.data_dir.join(&first.relative_file_path);
        let occupied = sandbox.data_dir.join(&second.relative_file_path);
        crate::infra::private_fs::write_new(&occupied, b"publication fixture sentinel").unwrap();
        assert!(
            service
                .attach_staged_media(&item.id, vec![first, second], None)
                .await
                .is_err()
        );
        assert!(!first_path.exists());
        assert_eq!(
            fs::read(&occupied).unwrap(),
            b"publication fixture sentinel"
        );
        assert!(service.list_item_media(&item.id).await.unwrap().is_empty());

        let layout = AppLayout::from_data_dir(sandbox.data_dir.clone());
        let mut db = crate::db::open_connection(&layout.database_file)
            .await
            .unwrap();
        sqlx::raw_sql(
            "CREATE TABLE approved_fixture (id TEXT PRIMARY KEY NOT NULL);
             CREATE TABLE failed_media_fixture (
                id TEXT REFERENCES approved_fixture(id) DEFERRABLE INITIALLY DEFERRED
             );
             CREATE TRIGGER reject_media_commit AFTER INSERT ON item_media
             BEGIN INSERT INTO failed_media_fixture VALUES (NEW.id); END;",
        )
        .execute(&mut db)
        .await
        .unwrap();
        let file = stage_media_fixture(&service, &item.id, "commit.png").await;
        let published_path = sandbox.data_dir.join(&file.relative_file_path);
        assert!(
            service
                .attach_staged_media(&item.id, vec![file], None)
                .await
                .is_err()
        );
        assert!(!published_path.exists());
        assert!(service.list_item_media(&item.id).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn media_batch_cancelled_before_commit_removes_stage_and_rows() {
        use std::time::Duration;

        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let item = service
            .create_item(blank_new_item("Media fixture"))
            .await
            .unwrap();
        let file = stage_media_fixture(&service, &item.id, "cancelled.png").await;
        let final_path = sandbox.data_dir.join(&file.relative_file_path);
        let stage_path = file.path().to_owned();
        let mut connection = service.repository.connect().await.unwrap();
        let mutable_guard = SqliteWardrobeRepository::begin_media_attachment(&mut connection)
            .await
            .unwrap();
        assert!(
            tokio::time::timeout(
                Duration::from_millis(40),
                service.attach_staged_media(&item.id, vec![file], None),
            )
            .await
            .is_err()
        );
        SqliteWardrobeRepository::commit_media_attachment(mutable_guard)
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while stage_path.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert!(!final_path.exists());
        assert!(service.list_item_media(&item.id).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn attach_and_list_item_media() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let item = service
            .create_item(NewItem {
                name: "Rain Shell".to_string(),
                category: None,
                subcategory: None,
                brand: None,
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: None,
                formality: None,
                status: None,
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create item");

        let media = service
            .attach_item_media(
                &item.id,
                NewItemMediaInput {
                    media_kind: String::new(),
                    original_filename: Some("shell.jpg".to_string()),
                    mime_type: "image/jpeg".to_string(),
                    caption: Some("Front".to_string()),
                    bytes: include_bytes!("../../tests/fixtures/media/swatch.jpg").to_vec(),
                },
            )
            .await
            .expect("attach media");

        let media_list = service.list_item_media(&item.id).await.expect("list media");

        assert_eq!(media.media_kind, "image");
        assert_eq!(media_list.len(), 1);
        assert!(
            sandbox
                .data_dir
                .join(&media_list[0].relative_file_path)
                .is_file()
        );
    }

    #[tokio::test]
    async fn media_deletion_queue_failure_rolls_back_the_item_graph_and_preserves_files() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let item = service
            .create_item(blank_new_item("Media deletion fixture"))
            .await
            .unwrap();
        let stage = stage_media_fixture(&service, &item.id, "fixture.png").await;
        let batch = service
            .attach_staged_media(&item.id, vec![stage], None)
            .await
            .unwrap();
        let media = &batch.media[0];
        let path = sandbox.data_dir.join(&media.relative_file_path);
        let tag = service
            .register_physical_tag(NewPhysicalTag {
                tag_type: "qr".into(),
                external_identifier: "deletion-fixture".into(),
                label: None,
                bound_entity_type: "item".into(),
                bound_entity_id: item.id.clone(),
                notes: None,
            })
            .await
            .unwrap();
        let mut connection = service.repository.connect().await.unwrap();
        sqlx::query(
            "CREATE TRIGGER reject_media_deletion BEFORE INSERT ON media_deletions
             BEGIN SELECT RAISE(ABORT, 'fixture journal write failure'); END",
        )
        .execute(&mut connection)
        .await
        .unwrap();

        assert!(
            service
                .delete_item_media(&item.id, &media.id)
                .await
                .is_err()
        );
        assert!(service.delete_item(&item.id).await.is_err());
        assert!(service.get_item(&item.id).await.unwrap().is_some());
        assert!(service.get_physical_tag(&tag.id).await.unwrap().is_some());
        assert_eq!(service.list_item_media(&item.id).await.unwrap().len(), 1);
        assert!(
            service
                .repository
                .list_media_deletions()
                .await
                .unwrap()
                .is_empty()
        );
        assert!(path.is_file());

        sqlx::query("DROP TRIGGER reject_media_deletion")
            .execute(&mut connection)
            .await
            .unwrap();
        service.delete_item(&item.id).await.unwrap();
        assert!(service.get_item(&item.id).await.unwrap().is_none());
        assert!(service.get_physical_tag(&tag.id).await.unwrap().is_none());
        assert!(
            service
                .repository
                .list_media_deletions()
                .await
                .unwrap()
                .is_empty()
        );
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn media_deletion_waits_for_the_last_reference_and_never_queues_an_unowned_path() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let owner = service
            .create_item(blank_new_item("Original item"))
            .await
            .unwrap();
        let other = service
            .create_item(blank_new_item("Other item"))
            .await
            .unwrap();
        let stage = stage_media_fixture(&service, &owner.id, "fixture.png").await;
        let batch = service
            .attach_staged_media(&owner.id, vec![stage], None)
            .await
            .unwrap();
        let media = &batch.media[0];
        let path = sandbox.data_dir.join(&media.relative_file_path);
        let mut connection = service.repository.connect().await.unwrap();
        sqlx::query(
            "INSERT INTO item_media (id, item_id, media_kind, relative_file_path, original_filename)
             VALUES ('legacy-alias', ?, 'image', ?, 'fixture.png')",
        ).bind(&other.id).bind(&media.relative_file_path).execute(&mut connection).await.unwrap();
        assert!(matches!(
            service.delete_item_media(&other.id, &media.id).await,
            Err(AppError::NotFound {
                code: "ITEM_MEDIA_NOT_FOUND",
                ..
            })
        ));
        assert!(path.is_file());
        assert!(
            service
                .repository
                .list_media_deletions()
                .await
                .unwrap()
                .is_empty()
        );

        service.delete_item(&owner.id).await.unwrap();
        assert!(path.is_file());
        assert_eq!(
            service
                .repository
                .list_media_deletions()
                .await
                .unwrap()
                .len(),
            1
        );
        service
            .delete_item_media(&other.id, "legacy-alias")
            .await
            .unwrap();
        assert!(!path.exists());
        assert!(
            service
                .repository
                .list_media_deletions()
                .await
                .unwrap()
                .is_empty()
        );

        let outside_path = sandbox
            .data_dir
            .join(format!("media/items/{}/outside.png", other.id));
        crate::infra::private_fs::create_dir_all(outside_path.parent().unwrap()).unwrap();
        crate::infra::private_fs::write_new(&outside_path, b"unrelated file fixture").unwrap();
        let third = service
            .create_item(blank_new_item("Legacy item"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO item_media (id, item_id, media_kind, relative_file_path, original_filename)
             VALUES ('legacy-outside', ?, 'image', ?, 'fixture.png')",
        ).bind(&third.id).bind(format!("media/items/{}/outside.png", other.id)).execute(&mut connection).await.unwrap();
        service
            .delete_item_media(&third.id, "legacy-outside")
            .await
            .unwrap();
        assert_eq!(fs::read(outside_path).unwrap(), b"unrelated file fixture");
        assert!(
            service
                .repository
                .list_media_deletions()
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn media_deletion_queue_preserves_a_file_appearing_after_the_original_was_missing() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let item = service
            .create_item(blank_new_item("Media identity fixture"))
            .await
            .unwrap();
        let stage = stage_media_fixture(&service, &item.id, "fixture.png").await;
        let batch = service
            .attach_staged_media(&item.id, vec![stage], None)
            .await
            .unwrap();
        let media = &batch.media[0];
        let path = sandbox.data_dir.join(&media.relative_file_path);
        fs::remove_file(&path).unwrap();

        let mut connection = service.repository.connect().await.unwrap();
        sqlx::query(
            "INSERT INTO item_media (id, item_id, media_kind, relative_file_path, original_filename)
             VALUES ('identity-legacy-alias', ?, 'image', ?, 'fixture.png')",
        ).bind(&item.id).bind(&media.relative_file_path).execute(&mut connection).await.unwrap();
        service
            .delete_item_media(&item.id, &media.id)
            .await
            .unwrap();
        let existing = service.repository.list_media_deletions().await.unwrap();
        assert_eq!(existing.len(), 1);
        assert!(existing[0].file_identity.is_none());

        crate::infra::private_fs::write_new(&path, b"replacement fixture").unwrap();
        service
            .delete_item_media(&item.id, "identity-legacy-alias")
            .await
            .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"replacement fixture");
        let retained = service.repository.list_media_deletions().await.unwrap();
        assert_eq!(retained.len(), 1);
        assert!(retained[0].file_identity.is_none());
    }

    #[tokio::test]
    async fn media_deletion_queue_does_not_recapture_a_case_alias_of_a_replacement() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let item = service
            .create_item(blank_new_item("Media alias fixture"))
            .await
            .unwrap();
        let stage = stage_media_fixture(&service, &item.id, "fixture.png").await;
        let batch = service
            .attach_staged_media(&item.id, vec![stage], None)
            .await
            .unwrap();
        let media = &batch.media[0];
        let path = sandbox.data_dir.join(&media.relative_file_path);
        let alias = media
            .relative_file_path
            .strip_suffix(".png")
            .unwrap()
            .to_string()
            + ".PNG";
        if !sandbox.data_dir.join(&alias).is_file() {
            // The alternate spelling is a distinct pathname on this volume.
            return;
        }
        let mut connection = service.repository.connect().await.unwrap();
        sqlx::query(
            "INSERT INTO item_media (id, item_id, media_kind, relative_file_path, original_filename)
             VALUES ('identity-case-alias', ?, 'image', ?, 'fixture.png')",
        ).bind(&item.id).bind(&alias).execute(&mut connection).await.unwrap();
        service
            .delete_item_media(&item.id, &media.id)
            .await
            .unwrap();
        let existing = service.repository.list_media_deletions().await.unwrap();
        assert_eq!(existing.len(), 1);
        assert!(existing[0].file_identity.is_some());

        let retained_original = path.with_extension("original-fixture");
        fs::rename(&path, &retained_original).unwrap();
        crate::infra::private_fs::write_new(&path, b"case alias replacement fixture").unwrap();
        service
            .delete_item_media(&item.id, "identity-case-alias")
            .await
            .unwrap();
        assert_eq!(fs::read(path).unwrap(), b"case alias replacement fixture");
        let retained = service.repository.list_media_deletions().await.unwrap();
        assert_eq!(retained.len(), 2);
        assert!(
            retained
                .iter()
                .any(|entry| entry.relative_path == alias && entry.file_identity.is_none())
        );
    }

    #[tokio::test]
    async fn delete_item_media_removes_record_and_file() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let item = service
            .create_item(NewItem {
                name: "Delete Test Shell".to_string(),
                ..blank_new_item("")
            })
            .await
            .expect("create item");

        let media = service
            .attach_item_media(
                &item.id,
                NewItemMediaInput {
                    media_kind: String::new(),
                    original_filename: Some("delete-shell.jpg".to_string()),
                    mime_type: "image/jpeg".to_string(),
                    caption: None,
                    bytes: include_bytes!("../../tests/fixtures/media/swatch.jpg").to_vec(),
                },
            )
            .await
            .expect("attach media");

        let media_path = sandbox.data_dir.join(&media.relative_file_path);
        assert!(media_path.is_file());

        service
            .delete_item_media(&item.id, &media.id)
            .await
            .expect("delete media");

        assert!(
            service
                .list_item_media(&item.id)
                .await
                .expect("list media")
                .is_empty()
        );
        assert!(!media_path.exists());
    }

    #[tokio::test]
    async fn delete_item_removes_media_files_and_bound_tags() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let item = service
            .create_item(NewItem {
                name: "Delete Test Coat".to_string(),
                ..blank_new_item("")
            })
            .await
            .expect("create item");

        let media = service
            .attach_item_media(
                &item.id,
                NewItemMediaInput {
                    media_kind: String::new(),
                    original_filename: Some("delete-coat.jpg".to_string()),
                    mime_type: "image/jpeg".to_string(),
                    caption: Some("Front".to_string()),
                    bytes: include_bytes!("../../tests/fixtures/media/swatch.jpg").to_vec(),
                },
            )
            .await
            .expect("attach media");

        let tag = service
            .register_physical_tag(NewPhysicalTag {
                tag_type: "nfc".to_string(),
                external_identifier: "DELETE-TEST-TAG".to_string(),
                label: Some("Delete Test Tag".to_string()),
                bound_entity_type: "item".to_string(),
                bound_entity_id: item.id.clone(),
                notes: None,
            })
            .await
            .expect("register tag");

        let media_path = sandbox.data_dir.join(&media.relative_file_path);
        assert!(media_path.exists());

        service.delete_item(&item.id).await.expect("delete item");

        assert!(
            service
                .get_item(&item.id)
                .await
                .expect("get item")
                .is_none()
        );
        assert!(!media_path.exists());
        assert!(
            service
                .resolve_physical_tag(ResolvePhysicalTagInput {
                    tag_type: tag.tag_type,
                    external_identifier: tag.external_identifier,
                })
                .await
                .expect("resolve tag")
                .is_none()
        );
    }

    #[tokio::test]
    async fn register_and_resolve_physical_tag_for_item() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let item = service
            .create_item(NewItem {
                name: "Corduroy Overshirt".to_string(),
                category: None,
                subcategory: None,
                brand: None,
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: None,
                formality: None,
                status: None,
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create item");

        let tag = service
            .register_physical_tag(NewPhysicalTag {
                tag_type: "nfc".to_string(),
                external_identifier: "04-A2-88-FF".to_string(),
                label: Some("Overshirt NFC".to_string()),
                bound_entity_type: "item".to_string(),
                bound_entity_id: item.id.clone(),
                notes: None,
            })
            .await
            .expect("register tag");

        let resolved = service
            .resolve_physical_tag(ResolvePhysicalTagInput {
                tag_type: "nfc".to_string(),
                external_identifier: "04-A2-88-FF".to_string(),
            })
            .await
            .expect("resolve tag")
            .expect("tag should resolve");

        assert_eq!(tag.bound_entity_type, "item");
        assert_eq!(resolved.tag.bound_entity_id, item.id);
        assert_eq!(resolved.entity_name.as_deref(), Some("Corduroy Overshirt"));
    }

    #[tokio::test]
    async fn register_physical_tag_for_location_validates_binding() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let location = service
            .create_location(NewLocation {
                name: "Cabin Bag".to_string(),
                location_type: "Luggage".to_string(),
                parent_id: None,
                notes: None,
            })
            .await
            .expect("create location");

        let tag = service
            .register_physical_tag(NewPhysicalTag {
                tag_type: "qr".to_string(),
                external_identifier: "bag-qr-001".to_string(),
                label: Some("Cabin bag code".to_string()),
                bound_entity_type: "location".to_string(),
                bound_entity_id: location.id.clone(),
                notes: Some("Printed sticker".to_string()),
            })
            .await
            .expect("register location tag");

        assert_eq!(tag.bound_entity_type, "location");
        assert_eq!(
            service.list_physical_tags().await.expect("list tags").len(),
            1
        );
    }

    #[tokio::test]
    async fn update_and_delete_physical_tag() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let location = service
            .create_location(NewLocation {
                name: "Travel Shelf".to_string(),
                location_type: "Shelf".to_string(),
                parent_id: None,
                notes: None,
            })
            .await
            .expect("create location");
        let item = service
            .create_item(blank_new_item("Travel Coat"))
            .await
            .expect("create item");
        let tag = service
            .register_physical_tag(NewPhysicalTag {
                tag_type: "nfc".to_string(),
                external_identifier: "tag-update-001".to_string(),
                label: Some("Shelf NFC".to_string()),
                bound_entity_type: "location".to_string(),
                bound_entity_id: location.id.clone(),
                notes: None,
            })
            .await
            .expect("register tag");

        let updated = service
            .update_physical_tag(
                &tag.id,
                UpdatePhysicalTagInput {
                    tag_type: "nfc".to_string(),
                    external_identifier: "tag-update-001".to_string(),
                    label: Some("Travel Coat NFC".to_string()),
                    bound_entity_type: "item".to_string(),
                    bound_entity_id: item.id.clone(),
                    notes: Some("Moved to garment tag".to_string()),
                },
            )
            .await
            .expect("update tag");

        assert_eq!(updated.label.as_deref(), Some("Travel Coat NFC"));
        assert_eq!(updated.bound_entity_type, "item");
        assert_eq!(updated.bound_entity_id, item.id);
        assert_eq!(updated.notes.as_deref(), Some("Moved to garment tag"));

        service
            .delete_physical_tag(&tag.id)
            .await
            .expect("delete tag");

        assert!(
            service
                .get_physical_tag(&tag.id)
                .await
                .expect("get deleted tag")
                .is_none()
        );
    }

    async fn pair_session_fixture(service: &WardrobeService) -> TrustedDeviceBundle {
        let approval = service
            .create_pairing_approval(NewPairingApproval {
                requested_device_name: Some("Session fixture".to_string()),
            })
            .await
            .expect("create approval");
        assert_eq!(approval.status, "pending");
        let bundle = service
            .complete_pairing(CompletePairingInput {
                pairing_code: approval.pairing_code,
                display_name: "Session fixture device".to_string(),
            })
            .await
            .expect("enroll fixture device");
        assert_eq!(bundle.device.status, "active");
        assert!(bundle.certificate_pem.contains("BEGIN CERTIFICATE"));
        assert!(bundle.private_key_pem.contains("BEGIN PRIVATE KEY"));
        bundle
    }

    fn sign_session_fixture(
        device_id: &str,
        private_key_pem: &str,
        challenge: String,
    ) -> OpenDeviceSessionRequest {
        use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair};

        let key = rcgen::KeyPair::from_pem(private_key_pem).expect("parse enrolled fixture key");
        let rng = SystemRandom::new();
        let signing_key =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &key.serialize_der(), &rng)
                .expect("load P-256 fixture signing key");
        let message = format!("MyWardrobeHelper/v1/session\n{device_id}\n{challenge}");
        let signed = signing_key
            .sign(&rng, message.as_bytes())
            .expect("sign challenge");
        OpenDeviceSessionRequest {
            device_id: device_id.into(),
            challenge,
            signature_der_hex: signed
                .as_ref()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            transport_kind: "https".into(),
            transport_address: None,
        }
    }

    async fn session_fixture_proof(
        service: &WardrobeService,
        bundle: &TrustedDeviceBundle,
    ) -> OpenDeviceSessionRequest {
        let challenge = service
            .issue_session_challenge(&bundle.device.id)
            .await
            .expect("issue fixture challenge");
        assert_eq!(challenge.expires_in_seconds, 60);
        sign_session_fixture(
            &bundle.device.id,
            &bundle.private_key_pem,
            challenge.challenge,
        )
    }

    #[tokio::test]
    async fn device_session_enforces_ownership_and_retires_previous_leases() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let bundle = pair_session_fixture(&service).await;
        assert_eq!(service.list_trusted_devices().await.unwrap().len(), 1);
        let proof = session_fixture_proof(&service, &bundle).await;
        let layout = AppLayout::from_data_dir(sandbox.data_dir.clone());
        let mut connection = crate::db::open_connection(&layout.database_file)
            .await
            .unwrap();
        let challenge_digest: String = sqlx::query_scalar(
            "SELECT challenge_sha256 FROM device_challenges WHERE device_id = ?",
        )
        .bind(&bundle.device.id)
        .fetch_one(&mut connection)
        .await
        .unwrap();
        assert!(challenge_digest == format!("{:x}", Sha256::digest(proof.challenge.as_bytes())));
        let first = service.open_device_session(proof).await.unwrap();
        assert_eq!(first.session_token.len(), 64);
        let bearer_digest: String =
            sqlx::query_scalar("SELECT session_token_sha256 FROM device_sessions WHERE id = ?")
                .bind(&first.session.id)
                .fetch_one(&mut connection)
                .await
                .unwrap();
        assert!(bearer_digest == format!("{:x}", Sha256::digest(first.session_token.as_bytes())));
        assert!(
            matches!(service.authorize_device_session(&first.session_token).await, Ok(session) if session.id == first.session.id)
        );
        let second = service
            .open_device_session(session_fixture_proof(&service, &bundle).await)
            .await
            .unwrap();
        let sessions = service.list_device_sessions().await.unwrap();
        assert_eq!(sessions.len(), 2);
        assert_eq!(
            sessions
                .iter()
                .filter(|session| session.status == "active")
                .count(),
            1
        );
        assert!(matches!(
            service.authorize_device_session(&first.session_token).await,
            Err(AppError::Security(SecurityError::SessionClosed))
        ));
        assert!(matches!(
            service
                .heartbeat_device_session(&first.session.id, &second.session_token)
                .await,
            Err(AppError::Security(SecurityError::Forbidden))
        ));
        assert!(matches!(
            service
                .close_authorized_device_session(
                    &first.session.id,
                    &second.session_token,
                    "fixture"
                )
                .await,
            Err(AppError::Security(SecurityError::Forbidden))
        ));
        assert!(matches!(
            service.heartbeat_device_session(&second.session.id, &second.session_token).await,
            Ok(session) if session.id == second.session.id
        ));
        service
            .close_authorized_device_session(&second.session.id, &second.session_token, "fixture")
            .await
            .unwrap();
        assert!(matches!(
            service
                .authorize_device_session(&second.session_token)
                .await,
            Err(AppError::Security(SecurityError::SessionClosed))
        ));
    }

    #[tokio::test]
    async fn device_session_close_checks_owner_without_probing_other_ids() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let bundle = pair_session_fixture(&service).await;
        let lease = service
            .open_device_session(session_fixture_proof(&service, &bundle).await)
            .await
            .unwrap();
        assert!(matches!(
            service
                .close_authorized_device_session(&lease.session.id, &"0".repeat(64), "fixture")
                .await,
            Err(AppError::Security(SecurityError::SessionRequired))
        ));
        assert!(matches!(
            service
                .close_authorized_device_session(
                    "fixture-missing-session",
                    &lease.session_token,
                    "fixture"
                )
                .await,
            Err(AppError::Security(SecurityError::Forbidden))
        ));
        let close = || {
            service.close_authorized_device_session(
                &lease.session.id,
                &lease.session_token,
                "fixture",
            )
        };
        let (first, second) = tokio::join!(close(), close());
        assert!(matches!(
            (first, second),
            (
                Ok(()),
                Err(AppError::Security(SecurityError::SessionClosed))
            ) | (
                Err(AppError::Security(SecurityError::SessionClosed)),
                Ok(())
            )
        ));
        assert!(matches!(
            close().await,
            Err(AppError::Security(SecurityError::SessionClosed))
        ));
        let closed = service
            .list_device_sessions()
            .await
            .unwrap()
            .into_iter()
            .find(|session| session.id == lease.session.id)
            .unwrap();
        assert_eq!(closed.status, "closed");
        assert_eq!(closed.end_reason.as_deref(), Some("fixture"));
    }

    #[tokio::test]
    async fn device_session_challenge_is_device_bound_expiring_and_single_use() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let bundle = pair_session_fixture(&service).await;
        let other = pair_session_fixture(&service).await;
        let old_proof = session_fixture_proof(&service, &bundle).await;
        let proof = session_fixture_proof(&service, &bundle).await;
        let wrong_key = sign_session_fixture(
            &bundle.device.id,
            &other.private_key_pem,
            proof.challenge.clone(),
        );
        assert!(matches!(
            service.open_device_session(wrong_key).await,
            Err(AppError::Security(SecurityError::SessionProofInvalid))
        ));
        assert!(matches!(
            service.open_device_session(old_proof).await,
            Err(AppError::Security(SecurityError::SessionProofInvalid))
        ));
        let layout = AppLayout::from_data_dir(sandbox.data_dir.clone());
        let mut connection = crate::db::open_connection(&layout.database_file)
            .await
            .unwrap();
        sqlx::query("UPDATE device_challenges SET expires_at = unixepoch() WHERE device_id = ?")
            .bind(&bundle.device.id)
            .execute(&mut connection)
            .await
            .unwrap();
        assert!(matches!(
            service.open_device_session(proof).await,
            Err(AppError::Security(SecurityError::SessionProofInvalid))
        ));
        let proof = session_fixture_proof(&service, &bundle).await;
        let mut attempts = tokio::task::JoinSet::new();
        for _ in 0..8 {
            let service = service.clone();
            let proof = proof.clone();
            attempts.spawn(async move { service.open_device_session(proof).await });
        }
        let mut opened = 0;
        while let Some(attempt) = attempts.join_next().await {
            match attempt.unwrap() {
                Ok(_) => opened += 1,
                Err(AppError::Security(SecurityError::SessionProofInvalid)) => (),
                Err(error) => panic!("unexpected authentication outcome: {error}"),
            }
        }
        assert_eq!(opened, 1);
    }

    #[tokio::test]
    async fn device_session_checks_authority_and_revokes_atomically() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let bundle = pair_session_fixture(&service).await;
        let lease = service
            .open_device_session(session_fixture_proof(&service, &bundle).await)
            .await
            .unwrap();
        let proof = session_fixture_proof(&service, &bundle).await;
        assert!(
            service
                .revoke_trusted_device("missing-device")
                .await
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            service.issue_session_challenge("missing-device").await,
            Err(AppError::Security(SecurityError::SessionProofInvalid))
        ));
        assert!(
            service
                .revoke_trusted_device(&bundle.device.id)
                .await
                .unwrap()
                .is_some()
        );
        assert!(matches!(
            service.authorize_device_session(&lease.session_token).await,
            Err(AppError::Security(SecurityError::DeviceRevoked))
        ));
        assert!(matches!(
            service.open_device_session(proof).await,
            Err(AppError::Security(SecurityError::DeviceRevoked))
        ));
        let layout = AppLayout::from_data_dir(sandbox.data_dir.clone());
        let mut connection = crate::db::open_connection(&layout.database_file)
            .await
            .unwrap();
        let pending: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM device_challenges")
            .fetch_one(&mut connection)
            .await
            .unwrap();
        assert_eq!(pending, 0);
        let legacy = pair_session_fixture(&service).await;
        sqlx::query("UPDATE trusted_devices SET status = 'repair_required' WHERE id = ?")
            .bind(&legacy.device.id)
            .execute(&mut connection)
            .await
            .unwrap();
        assert!(matches!(
            service.issue_session_challenge(&legacy.device.id).await,
            Err(AppError::Security(SecurityError::RepairRequired))
        ));
    }

    #[tokio::test]
    async fn device_session_heartbeat_caps_expiry_and_never_resurrects() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let bundle = pair_session_fixture(&service).await;
        let lease = service
            .open_device_session(session_fixture_proof(&service, &bundle).await)
            .await
            .unwrap();
        let layout = AppLayout::from_data_dir(sandbox.data_dir.clone());
        let mut connection = crate::db::open_connection(&layout.database_file)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE device_sessions
             SET started_at = datetime('now', '-23 hours', '-59 minutes', '-30 seconds')
             WHERE id = ?",
        )
        .bind(&lease.session.id)
        .execute(&mut connection)
        .await
        .unwrap();
        assert!(
            service
                .heartbeat_device_session(&lease.session.id, &lease.session_token)
                .await
                .is_ok()
        );
        let lifetime: i64 = sqlx::query_scalar(
            "SELECT unixepoch(expires_at) - unixepoch(started_at) FROM device_sessions WHERE id = ?",
        )
        .bind(&lease.session.id).fetch_one(&mut connection).await.unwrap();
        assert_eq!(lifetime, 24 * 60 * 60);
        sqlx::query("UPDATE device_sessions SET expires_at = CURRENT_TIMESTAMP WHERE id = ?")
            .bind(&lease.session.id)
            .execute(&mut connection)
            .await
            .unwrap();
        assert!(matches!(
            service
                .heartbeat_device_session(&lease.session.id, &lease.session_token)
                .await,
            Err(AppError::Security(SecurityError::SessionExpired))
        ));
        sqlx::query("UPDATE device_sessions
                     SET started_at = datetime('now', '-24 hours'), expires_at = datetime('now', '+1 hour')
                     WHERE id = ?")
            .bind(&lease.session.id).execute(&mut connection).await.unwrap();
        assert!(matches!(
            service.authorize_device_session(&lease.session_token).await,
            Err(AppError::Security(SecurityError::SessionExpired))
        ));
    }

    #[tokio::test]
    async fn patch_item_preserves_omissions_and_clears_nullable_fields() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let item = service
            .create_item(blank_new_item("Fixture coat"))
            .await
            .unwrap();
        let layout = AppLayout::from_data_dir(sandbox.data_dir.clone());
        let mut connection = crate::db::open_connection(&layout.database_file)
            .await
            .unwrap();
        sqlx::query("UPDATE items SET lifecycle_state = 'legacy-value', season = 'winter', usage_contexts_json = '[]', updated_at = '2000-01-01 00:00:00' WHERE id = ?")
            .bind(&item.id)
            .execute(&mut connection).await.unwrap();
        let empty = service
            .patch_item(&item.id, Default::default())
            .await
            .unwrap();
        assert_eq!(empty.updated_at, "2000-01-01 00:00:00");

        for (field, value) in [
            ("brand", serde_json::json!("Fixture brand")),
            ("notes", serde_json::json!("Fixture notes")),
            ("purchase_price", serde_json::json!(42.5)),
            ("last_cleaned_on", serde_json::json!("2024-02-29")),
        ] {
            let set = serde_json::from_value(serde_json::json!({ field: value })).unwrap();
            let saved = service.patch_item(&item.id, set).await.unwrap();
            assert_eq!(serde_json::to_value(saved).unwrap()[field], value);
            let clear = serde_json::from_value(serde_json::json!({ field: null })).unwrap();
            let cleared = service.patch_item(&item.id, clear).await.unwrap();
            assert!(serde_json::to_value(&cleared).unwrap()[field].is_null());
            assert_eq!(cleared.lifecycle_state.as_deref(), Some("legacy-value"));
        }
        let raw_contexts: String =
            sqlx::query_scalar("SELECT usage_contexts_json FROM items WHERE id = ?")
                .bind(&item.id)
                .fetch_one(&mut connection)
                .await
                .unwrap();
        assert_eq!(raw_contexts, "[]");
        let direct_location =
            serde_json::from_value(serde_json::json!({"current_location_id": null})).unwrap();
        assert!(matches!(
            service.patch_item(&item.id, direct_location).await,
            Err(AppError::UseMoveEndpoint)
        ));
    }

    #[tokio::test]
    async fn patch_item_season_replaces_only_seasonal_contexts() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let mut input = blank_new_item("Fixture coat");
        input.usage_contexts = vec!["winter".into(), "skiing".into(), "autumn".into()];
        let item = service.create_item(input).await.unwrap();
        for (json, contexts, season) in [
            (
                serde_json::json!({"season": " Spring "}),
                vec!["skiing", "spring"],
                Some("spring"),
            ),
            (serde_json::json!({"season": null}), vec!["skiing"], None),
            (
                serde_json::json!({"season": "winter", "usage_contexts": ["tennis"]}),
                vec!["tennis"],
                None,
            ),
            (
                serde_json::json!({"season": "winter", "usage_contexts": []}),
                vec![],
                None,
            ),
        ] {
            let updated = service
                .patch_item(&item.id, serde_json::from_value(json).unwrap())
                .await
                .unwrap();
            assert_eq!(updated.usage_contexts, contexts);
            assert_eq!(updated.season.as_deref(), season);
        }
    }

    #[tokio::test]
    async fn patch_item_concurrent_disjoint_updates_merge_the_latest_row() {
        use std::time::Duration;

        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let item = service
            .create_item(blank_new_item("Fixture coat"))
            .await
            .unwrap();
        let mut connection = service.repository.connect().await.unwrap();
        let blocker = SqliteWardrobeRepository::begin_wardrobe_write(&mut connection)
            .await
            .unwrap();
        let brand = service.patch_item(
            &item.id,
            serde_json::from_value(serde_json::json!({"brand":"Fixture brand"})).unwrap(),
        );
        let notes = service.patch_item(
            &item.id,
            serde_json::from_value(serde_json::json!({"notes":"Fixture note"})).unwrap(),
        );
        tokio::pin!(brand, notes);
        assert!(
            tokio::time::timeout(Duration::from_millis(30), async {
                tokio::join!(brand.as_mut(), notes.as_mut())
            })
            .await
            .is_err()
        );
        SqliteWardrobeRepository::commit_wardrobe_transaction(blocker)
            .await
            .unwrap();
        let (brand, notes) = tokio::join!(brand, notes);
        assert!(brand.is_ok() && notes.is_ok());

        let merged = service.get_item(&item.id).await.unwrap().unwrap();
        assert_eq!(merged.brand.as_deref(), Some("Fixture brand"));
        assert_eq!(merged.notes.as_deref(), Some("Fixture note"));
    }

    #[tokio::test]
    async fn dates_trip_patch_checks_effective_order_and_allows_legacy_repair() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let trip_input = |start: &str, end: &str| NewTrip {
            name: "Date fixture trip".into(),
            destination: None,
            start_date: Some(start.into()),
            end_date: Some(end.into()),
            trip_type: None,
            luggage_type: None,
            notes: None,
        };
        assert!(matches!(
            service.create_trip(trip_input("2024-02-30", "2024-03-01")).await,
            Err(AppError::InvalidField { field, ..}) if field == "start_date"
        ));
        assert!(matches!(
            service.create_trip(trip_input("2024-03-01", "2024-02-29")).await,
            Err(AppError::InvalidField { field, ..}) if field == "end_date"
        ));
        let trip = service
            .create_trip(trip_input("2024-02-29", "2024-02-29"))
            .await
            .unwrap();
        for change in [
            serde_json::json!({"end_date":"2024-02-28"}),
            serde_json::json!({"start_date":"2024-03-01"}),
        ] {
            assert!(matches!(
                service.patch_trip(&trip.id, serde_json::from_value(change).unwrap()).await,
                Err(AppError::InvalidField { field, ..}) if field == "end_date"
            ));
        }

        let mut connection = service.repository.connect().await.unwrap();
        sqlx::query("UPDATE trips SET start_date = '2024-99-99' WHERE id = ?")
            .bind(&trip.id)
            .execute(&mut connection)
            .await
            .unwrap();
        let partially_repaired = service
            .patch_trip(
                &trip.id,
                serde_json::from_value(
                    serde_json::json!({"notes":"Fixture", "end_date":"2019-01-01"}),
                )
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(partially_repaired.start_date.as_deref(), Some("2024-99-99"));
        assert_eq!(partially_repaired.end_date.as_deref(), Some("2019-01-01"));
        let repaired = service
            .patch_trip(
                &trip.id,
                serde_json::from_value(serde_json::json!({"start_date":"2018-01-01"})).unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(repaired.start_date.as_deref(), Some("2018-01-01"));
        let cleared = service
            .patch_trip(
                &trip.id,
                serde_json::from_value(serde_json::json!({"end_date":" "})).unwrap(),
            )
            .await
            .unwrap();
        assert!(cleared.end_date.is_none());

        // An unrelated PATCH also leaves a preexisting reversed range intact.
        sqlx::query("UPDATE trips SET end_date = '0001-01-01' WHERE id = ?")
            .bind(&trip.id)
            .execute(&mut connection)
            .await
            .unwrap();
        let notes = service
            .patch_trip(
                &trip.id,
                serde_json::from_value(serde_json::json!({"notes":"Only notes changed"})).unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(notes.start_date.as_deref(), Some("2018-01-01"));
        assert_eq!(notes.end_date.as_deref(), Some("0001-01-01"));
    }

    #[tokio::test]
    async fn patch_trip_and_trip_item_clear_independently_and_enforce_parent() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let named_trip = |name: &str| NewTrip {
            name: name.into(),
            destination: Some("Fixture town".into()),
            notes: Some("Fixture travel note".into()),
            start_date: None,
            end_date: None,
            trip_type: None,
            luggage_type: None,
        };
        let trip = service
            .create_trip(named_trip("Fixture trip"))
            .await
            .unwrap();
        let other = service
            .create_trip(named_trip("Other fixture trip"))
            .await
            .unwrap();
        let patch = serde_json::from_value(serde_json::json!({"notes":null})).unwrap();
        let destination_kept = service.patch_trip(&trip.id, patch).await.unwrap();
        assert!(destination_kept.notes.is_none());
        assert_eq!(destination_kept.destination, trip.destination);

        let item = service
            .create_item(blank_new_item("Fixture coat"))
            .await
            .unwrap();
        let entry = service
            .add_trip_item(
                &trip.id,
                NewTripItem {
                    item_id: item.id,
                    planned_day: Some("2024-02-29".into()),
                    status: Some("packed".into()),
                    notes: Some("Fixture bag".into()),
                },
            )
            .await
            .unwrap();
        let patch = || serde_json::from_value(serde_json::json!({"notes": null})).unwrap();
        assert!(matches!(
            service.patch_trip_item(&other.id, &entry.id, patch()).await,
            Err(AppError::NotFound {
                code: "TRIP_ITEM_NOT_FOUND",
                ..
            })
        ));
        assert!(matches!(
            service
                .patch_trip_item("fixture-missing-trip", &entry.id, patch())
                .await,
            Err(AppError::NotFound {
                code: "TRIP_NOT_FOUND",
                ..
            })
        ));
        let saved = service
            .patch_trip_item(&trip.id, &entry.id, patch())
            .await
            .unwrap();
        assert_eq!(saved.planned_day, entry.planned_day);
        assert_eq!(saved.status, entry.status);
        assert_eq!(saved.item_name.as_deref(), Some("Fixture coat"));
        assert!(saved.notes.is_none());
    }

    #[tokio::test]
    async fn nested_trip_delete_checks_scope_and_never_succeeds_twice() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let trip_input = |name: &str| NewTrip {
            name: name.into(),
            destination: None,
            start_date: None,
            end_date: None,
            trip_type: None,
            luggage_type: None,
            notes: None,
        };
        let trip = service
            .create_trip(trip_input("Fixture trip"))
            .await
            .unwrap();
        let other = service
            .create_trip(trip_input("Other fixture trip"))
            .await
            .unwrap();
        let item = service
            .create_item(blank_new_item("Fixture coat"))
            .await
            .unwrap();
        let entry = service
            .add_trip_item(
                &trip.id,
                NewTripItem {
                    item_id: item.id,
                    planned_day: None,
                    status: Some("packed".into()),
                    notes: None,
                },
            )
            .await
            .unwrap();

        assert!(matches!(
            service
                .remove_trip_item("fixture-missing-trip", &entry.id)
                .await,
            Err(AppError::NotFound {
                code: "TRIP_NOT_FOUND",
                ..
            })
        ));
        assert!(matches!(
            service.remove_trip_item(&other.id, &entry.id).await,
            Err(AppError::NotFound {
                code: "TRIP_ITEM_NOT_FOUND",
                ..
            })
        ));
        assert!(matches!(
            service
                .remove_trip_item(&trip.id, "fixture-missing-entry")
                .await,
            Err(AppError::NotFound {
                code: "TRIP_ITEM_NOT_FOUND",
                ..
            })
        ));
        assert!(matches!(
            service.remove_trip_item(&trip.id, " ").await,
            Err(AppError::InvalidField {field, ..}) if field == "trip_item_id"
        ));
        assert_eq!(
            service.list_trip_items(&trip.id).await.unwrap(),
            vec![entry.clone()]
        );

        let mut legacy = service.repository.connect().await.unwrap();
        sqlx::query("PRAGMA foreign_keys = OFF")
            .execute(&mut legacy)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO trip_items (id, trip_id, item_id)
             VALUES ('fixture-legacy-entry', 'fixture-missing-trip', ?)",
        )
        .bind(&entry.item_id)
        .execute(&mut legacy)
        .await
        .unwrap();
        assert!(matches!(
            service
                .patch_trip_item(
                    "fixture-missing-trip",
                    "fixture-legacy-entry",
                    Default::default()
                )
                .await,
            Err(AppError::NotFound {
                code: "TRIP_NOT_FOUND",
                ..
            })
        ));
        assert!(matches!(
            service
                .remove_trip_item("fixture-missing-trip", "fixture-legacy-entry")
                .await,
            Err(AppError::NotFound {
                code: "TRIP_NOT_FOUND",
                ..
            })
        ));

        let (first, second) = tokio::join!(
            service.remove_trip_item(&trip.id, &entry.id),
            service.remove_trip_item(&trip.id, &entry.id),
        );
        assert!(matches!(
            (first, second),
            (
                Ok(()),
                Err(AppError::NotFound {
                    code: "TRIP_ITEM_NOT_FOUND",
                    ..
                })
            ) | (
                Err(AppError::NotFound {
                    code: "TRIP_ITEM_NOT_FOUND",
                    ..
                }),
                Ok(())
            )
        ));
        assert!(service.list_trip_items(&trip.id).await.unwrap().is_empty());
        assert!(matches!(
            service
                .patch_trip_item(&trip.id, &entry.id, Default::default())
                .await,
            Err(AppError::NotFound {
                code: "TRIP_ITEM_NOT_FOUND",
                ..
            })
        ));
    }

    #[tokio::test]
    async fn patch_tag_clears_nullable_values_and_checks_binding_and_conflicts() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let item = service
            .create_item(blank_new_item("Fixture coat"))
            .await
            .unwrap();
        let input = |identifier: &str| NewPhysicalTag {
            tag_type: "qr".into(),
            external_identifier: identifier.into(),
            label: Some("Fixture label".into()),
            bound_entity_type: "item".into(),
            bound_entity_id: item.id.clone(),
            notes: Some("Fixture note".into()),
        };
        let tag = service
            .register_physical_tag(input("fixture-tag"))
            .await
            .unwrap();
        service
            .register_physical_tag(input("fixture-other-tag"))
            .await
            .unwrap();
        let clear = serde_json::from_value(serde_json::json!({"label":null})).unwrap();
        let updated = service.patch_physical_tag(&tag.id, clear).await.unwrap();
        assert!(updated.label.is_none());
        assert_eq!(updated.notes, tag.notes);
        let duplicate =
            serde_json::from_value(serde_json::json!({"external_identifier":"fixture-other-tag"}))
                .unwrap();
        assert!(matches!(
            service.patch_physical_tag(&tag.id, duplicate).await,
            Err(AppError::Conflict { .. })
        ));
        let wrong_target =
            serde_json::from_value(serde_json::json!({"bound_entity_type":"location"})).unwrap();
        assert!(matches!(
            service.patch_physical_tag(&tag.id, wrong_target).await,
            Err(AppError::Conflict { .. })
        ));
        assert_eq!(
            service.get_physical_tag(&tag.id).await.unwrap().unwrap(),
            updated
        );
    }

    #[tokio::test]
    async fn reference_item_and_location_writes_distinguish_malformed_missing_and_conflicting_ids()
    {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let fixture = service
            .create_item(blank_new_item("Reference fixture"))
            .await
            .unwrap();
        let location = service
            .create_location(NewLocation {
                name: "Fixture room".into(),
                location_type: "room".into(),
                parent_id: None,
                notes: None,
            })
            .await
            .unwrap();
        let malformed = format!("{}\n", location.id);
        for (reference, code, field) in [
            (" ", "INVALID_REQUEST", Some("current_location_id")),
            (&malformed, "INVALID_REQUEST", Some("current_location_id")),
            ("unknown-location", "LOCATION_NOT_FOUND", None),
            (&fixture.id, "CONFLICT", None),
        ] {
            let item = NewItem {
                current_location_id: Some(reference.into()),
                ..blank_new_item("Reference")
            };
            let error = service.create_item(item).await.unwrap_err();
            let (actual, _, details) = error.public_parts();
            assert_eq!(actual, code);
            assert_eq!(
                details
                    .as_ref()
                    .and_then(|details| details["field"].as_str()),
                field
            );
        }
        let missing_parent = service
            .create_location(NewLocation {
                name: "Fixture drawer".into(),
                location_type: "drawer".into(),
                parent_id: Some("missing-parent".into()),
                notes: None,
            })
            .await;
        assert!(matches!(
            missing_parent,
            Err(AppError::NotFound {
                code: "LOCATION_NOT_FOUND",
                ..
            })
        ));
        let move_input = |target: &str| MoveItemInput {
            to_location_id: Some(target.into()),
            reason: None,
            notes: None,
        };
        assert!(matches!(
            service
                .move_item(&fixture.id, move_input(&fixture.id))
                .await,
            Err(AppError::Conflict { .. })
        ));
        let initial = service
            .move_item(&fixture.id, move_input(&location.id))
            .await
            .unwrap();
        assert_eq!(
            initial.item.current_location_id.as_deref(),
            Some(location.id.as_str())
        );
        let update_input = UpdateItemInput {
            current_location_id: Some("unknown-location".into()),
            ..blank_update_item("Reference name")
        };
        assert!(matches!(
            service.update_item(&fixture.id, update_input).await,
            Err(AppError::NotFound {
                code: "LOCATION_NOT_FOUND",
                ..
            })
        ));
        assert_eq!(
            service
                .get_item(&fixture.id)
                .await
                .unwrap()
                .unwrap()
                .current_location_id,
            initial.item.current_location_id
        );
    }

    #[tokio::test]
    async fn reference_tag_creation_is_unique_under_concurrency_and_resolve_checks_legacy_binding()
    {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let location = service
            .create_location(NewLocation {
                name: "Fixture room".into(),
                location_type: "room".into(),
                parent_id: None,
                notes: None,
            })
            .await
            .unwrap();
        let new_tag = NewPhysicalTag {
            tag_type: "qr".into(),
            external_identifier: "fixture-race-tag".into(),
            label: None,
            bound_entity_type: "location".into(),
            bound_entity_id: location.id.clone(),
            notes: None,
        };
        let (first, second) = tokio::join!(
            service.register_physical_tag(new_tag.clone()),
            service.register_physical_tag(new_tag),
        );
        assert!(matches!(
            (first, second),
            (Ok(_), Err(AppError::Conflict { .. })) | (Err(AppError::Conflict { .. }), Ok(_))
        ));
        let resolve = || ResolvePhysicalTagInput {
            tag_type: "qr".into(),
            external_identifier: "fixture-race-tag".into(),
        };
        assert_eq!(
            service
                .resolve_physical_tag(resolve())
                .await
                .unwrap()
                .unwrap()
                .entity_name
                .as_deref(),
            Some("Fixture room")
        );
        let mut connection = service.repository.connect().await.unwrap();
        sqlx::query("DELETE FROM locations WHERE id = ?")
            .bind(&location.id)
            .execute(&mut connection)
            .await
            .unwrap();
        assert!(matches!(
            service.resolve_physical_tag(resolve()).await,
            Err(AppError::NotFound {
                code: "LOCATION_NOT_FOUND",
                ..
            })
        ));
    }

    #[tokio::test]
    async fn reference_write_after_concurrent_deletion_returns_not_found_without_insert() {
        use std::time::Duration;

        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;
        let target = service
            .create_location(NewLocation {
                name: "Fixture room".into(),
                location_type: "room".into(),
                parent_id: None,
                notes: None,
            })
            .await
            .unwrap();
        let mut connection = service.repository.connect().await.unwrap();
        let mut deletion = SqliteWardrobeRepository::begin_wardrobe_write(&mut connection)
            .await
            .unwrap();
        sqlx::query("DELETE FROM locations WHERE id = ?")
            .bind(&target.id)
            .execute(&mut *deletion)
            .await
            .unwrap();
        let create = service.create_item(NewItem {
            current_location_id: Some(target.id),
            ..blank_new_item("Reference fixture")
        });
        tokio::pin!(create);
        assert!(
            tokio::time::timeout(Duration::from_millis(30), create.as_mut())
                .await
                .is_err()
        );
        SqliteWardrobeRepository::commit_wardrobe_transaction(deletion)
            .await
            .unwrap();
        assert!(matches!(
            create.await,
            Err(AppError::NotFound {
                code: "LOCATION_NOT_FOUND",
                ..
            })
        ));
        assert!(service.list_items().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn item_filters_cover_required_fields_and_query() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let location = service
            .create_location(NewLocation {
                name: "Travel Shelf".to_string(),
                location_type: "Shelf".to_string(),
                parent_id: None,
                notes: None,
            })
            .await
            .expect("create location");
        let item = service
            .create_item(NewItem {
                name: "Summer Blazer".to_string(),
                category: Some("Outerwear".to_string()),
                subcategory: None,
                brand: Some("Example".to_string()),
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: Some("Summer".to_string()),
                formality: None,
                status: Some("ready".to_string()),
                current_location_id: Some(location.id.clone()),
                notes: Some("Pack for Rome".to_string()),
                ..blank_new_item("")
            })
            .await
            .expect("create filtered item");
        service
            .create_item(NewItem {
                name: "Winter Coat".to_string(),
                category: Some("Outerwear".to_string()),
                subcategory: None,
                brand: Some("Archive".to_string()),
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: Some("Winter".to_string()),
                formality: None,
                status: Some("storage".to_string()),
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create second item");

        assert_eq!(
            service
                .list_items_filtered(ItemFilter {
                    category: Some("Outerwear".to_string()),
                    ..ItemFilter::default()
                })
                .await
                .expect("category filter")
                .len(),
            2
        );
        assert_eq!(
            service
                .list_items_filtered(ItemFilter {
                    brand: Some("Example".to_string()),
                    ..ItemFilter::default()
                })
                .await
                .expect("brand filter")
                .len(),
            1
        );
        assert_eq!(
            service
                .list_items_filtered(ItemFilter {
                    season: Some("Summer".to_string()),
                    ..ItemFilter::default()
                })
                .await
                .expect("season filter")[0]
                .id,
            item.id
        );
        assert_eq!(
            service
                .list_items_filtered(ItemFilter {
                    current_location_id: Some(location.id.clone()),
                    ..ItemFilter::default()
                })
                .await
                .expect("location filter")
                .len(),
            1
        );
        assert_eq!(
            service
                .list_items_filtered(ItemFilter {
                    status: Some("ready".to_string()),
                    ..ItemFilter::default()
                })
                .await
                .expect("status filter")
                .len(),
            1
        );
        assert_eq!(
            service
                .list_items_filtered(ItemFilter {
                    query: Some("rome".to_string()),
                    ..ItemFilter::default()
                })
                .await
                .expect("query filter")
                .len(),
            1
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn dates_both_suggestion_paths_return_the_same_field_errors() {
        let sandbox = ServiceSandbox::new();
        for (field, invalid) in [
            ("recorded_use_dates", serde_json::json!(["2100-02-29"])),
            ("production_date", serde_json::json!("0000")),
            ("acquired_on", serde_json::json!("2024-02-30")),
            ("last_cleaned_on", serde_json::json!("1900-02-29")),
            ("last_repaired_on", serde_json::json!("2024-04-31")),
        ] {
            let suggestion = serde_json::json!({
                "summary": "Synthetic date suggestion",
                "warnings": [],
                field: invalid
            });
            let service = sandbox
                .service_with_fake_codex(&suggestion.to_string())
                .await;
            let pasted = serde_json::json!({
                "format": EXTERNAL_ITEM_SUGGESTION_FORMAT,
                "suggestion": suggestion
            });
            let manual = service
                .import_external_item_suggestion(&pasted.to_string())
                .unwrap_err();
            let fake = service
                .analyze_item_photo(AnalyzeItemPhotoInput {
                    original_filename: Some("date-fixture.jpg".into()),
                    mime_type: "image/jpeg".into(),
                    bytes: include_bytes!("../../tests/fixtures/media/swatch.jpg").to_vec(),
                })
                .await
                .unwrap_err();
            let (code, message, details) = manual.public_parts();
            assert_eq!(code, "INVALID_REQUEST");
            assert_eq!(
                details
                    .as_ref()
                    .and_then(|details| details["field"].as_str()),
                Some(field)
            );
            assert_eq!(fake.public_parts(), (code, message, details));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn analyze_item_photo_returns_structured_suggestion() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox
            .service_with_fake_codex(
                r#"{
                    "name":"Blue Oxford Shirt",
                    "category":"Tops",
                    "subcategory":"Button-Down Shirt",
                    "brand":null,
                    "size":null,
                    "color_primary":"Blue",
                    "color_secondary":"White",
                    "material":"Cotton",
                    "season":"Spring",
                    "usage_contexts":["spring","business-casual"],
                    "formality":"Smart Casual",
                    "status":null,
                    "lifecycle_state":null,
                    "remembered_last_used":null,
                    "recorded_use_dates":[],
                    "production_date":null,
                    "acquired_on":null,
                    "purchase_price":null,
                    "acquisition_source":null,
                    "provenance_type":null,
                    "care_instructions":null,
                    "last_cleaned_on":null,
                    "last_repaired_on":null,
                    "needs_repair":null,
                    "condition_level":"good",
                    "condition_issues":["slight wrinkling"],
                    "fit_notes":"Classic regular fit.",
                    "alteration_notes":null,
                    "notes":"Looks like a striped oxford shirt.",
                    "summary":"The photo appears to show a blue striped button-down shirt.",
                    "warnings":["Brand is not visible."]
                }"#,
            )
            .await;

        let suggestion = service
            .analyze_item_photo(AnalyzeItemPhotoInput {
                original_filename: Some("shirt.jpg".to_string()),
                mime_type: "image/jpeg".to_string(),
                bytes: include_bytes!("../../tests/fixtures/media/swatch.jpg").to_vec(),
            })
            .await
            .expect("photo analysis should succeed");

        assert_eq!(suggestion.name.as_deref(), Some("Blue Oxford Shirt"));
        assert_eq!(suggestion.category.as_deref(), Some("Tops"));
        assert_eq!(suggestion.color_primary.as_deref(), Some("Blue"));
        assert_eq!(
            suggestion.summary,
            "The photo appears to show a blue striped button-down shirt."
        );
        assert_eq!(suggestion.warnings, vec!["Brand is not visible."]);
    }

    #[tokio::test]
    async fn imported_external_item_suggestion_reuses_normalized_shape() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let suggestion = service
            .import_external_item_suggestion(
                r#"```json
{
  "format": "MWH_ITEM_SUGGESTION_V1",
  "suggestion": {
    "name": "  Navy Overshirt  ",
    "category": " Tops ",
    "subcategory": null,
    "brand": "",
    "size": null,
    "color_primary": " Navy ",
    "color_secondary": null,
    "material": " Cotton ",
    "season": " Autumn ",
    "usage_contexts": [" Autumn ", " weekend "],
    "formality": null,
    "status": null,
    "lifecycle_state": " archive ",
    "remembered_last_used": " last autumn ",
    "recorded_use_dates": [" 2026-01-02 ", "2026-01-10"],
    "production_date": " 2023 ",
    "acquired_on": " 2025-02-02 ",
    "purchase_price": 89.5,
    "acquisition_source": " Vintage market ",
    "provenance_type": " second-hand ",
    "care_instructions": " Hand wash cold. ",
    "last_cleaned_on": " 2026-02-15 ",
    "last_repaired_on": null,
    "needs_repair": true,
    "condition_level": " good ",
    "condition_issues": [" Fading at collar ", ""],
    "fit_notes": " Boxy fit. ",
    "alteration_notes": null,
    "notes": " Layering piece. ",
    "summary": "  The image appears to show a navy overshirt. ",
    "warnings": [" Brand label is hidden. ", ""]
  }
}
```"#,
            )
            .expect("external suggestion should parse");

        assert_eq!(suggestion.name.as_deref(), Some("Navy Overshirt"));
        assert_eq!(suggestion.category.as_deref(), Some("Tops"));
        assert_eq!(suggestion.brand, None);
        assert_eq!(suggestion.color_primary.as_deref(), Some("Navy"));
        assert_eq!(suggestion.material.as_deref(), Some("Cotton"));
        assert_eq!(suggestion.usage_contexts, vec!["Autumn", "weekend"]);
        assert_eq!(suggestion.lifecycle_state.as_deref(), Some("archive"));
        assert_eq!(
            suggestion.remembered_last_used.as_deref(),
            Some("last autumn")
        );
        assert_eq!(
            suggestion.recorded_use_dates,
            vec!["2026-01-02", "2026-01-10"]
        );
        assert_eq!(suggestion.production_date.as_deref(), Some("2023"));
        assert_eq!(suggestion.acquired_on.as_deref(), Some("2025-02-02"));
        assert_eq!(suggestion.purchase_price, Some(89.5));
        assert_eq!(
            suggestion.acquisition_source.as_deref(),
            Some("Vintage market")
        );
        assert_eq!(suggestion.provenance_type.as_deref(), Some("second-hand"));
        assert_eq!(
            suggestion.care_instructions.as_deref(),
            Some("Hand wash cold.")
        );
        assert_eq!(suggestion.last_cleaned_on.as_deref(), Some("2026-02-15"));
        assert_eq!(suggestion.needs_repair, Some(true));
        assert_eq!(suggestion.condition_level.as_deref(), Some("good"));
        assert_eq!(suggestion.condition_issues, vec!["Fading at collar"]);
        assert_eq!(suggestion.fit_notes.as_deref(), Some("Boxy fit."));
        assert_eq!(
            suggestion.summary,
            "The image appears to show a navy overshirt."
        );
        assert_eq!(suggestion.warnings, vec!["Brand label is hidden."]);
    }

    #[tokio::test]
    async fn imported_external_item_suggestion_accepts_fenced_json_with_extra_prose() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let pasted = r#"Here is the JSON you asked for:

```json
{
  “format”: “MWH_ITEM_SUGGESTION_V1”,
  “suggestion”: {
    “name”: “Olive Overshirt”,
    “category”: “Outerwear”,
    “subcategory”: null,
    “brand”: null,
    “size”: null,
    “color_primary”: “Olive”,
    “color_secondary”: null,
    “material”: “Cotton”,
    “season”: null,
    “usage_contexts”: [“spring”, “fall”],
    “formality”: null,
    “status”: null,
    “lifecycle_state”: null,
    “remembered_last_used”: null,
    “recorded_use_dates”: [],
    “production_date”: null,
    “acquired_on”: null,
    “purchase_price”: null,
    “acquisition_source”: null,
    “provenance_type”: null,
    “care_instructions”: null,
    “last_cleaned_on”: null,
    “last_repaired_on”: null,
    “needs_repair”: null,
    “condition_level”: null,
    “condition_issues”: [],
    “fit_notes”: null,
    “alteration_notes”: null,
    “notes”: null,
    “summary”: “The image appears to show an olive overshirt.”,
    “warnings”: []
  }
}
```

Hope that helps."#;

        let suggestion = service
            .import_external_item_suggestion(pasted)
            .expect("external suggestion with prose should parse");

        assert_eq!(suggestion.name.as_deref(), Some("Olive Overshirt"));
        assert_eq!(suggestion.category.as_deref(), Some("Outerwear"));
        assert_eq!(
            suggestion.usage_contexts,
            vec!["spring".to_string(), "fall".to_string()]
        );
    }

    #[tokio::test]
    async fn imported_external_item_suggestion_rejects_wrong_format() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let error = service
            .import_external_item_suggestion(
                r#"{
  "format": "WRONG_FORMAT",
  "suggestion": {
    "name": "Belt",
    "category": "Accessories",
    "subcategory": null,
    "brand": null,
    "size": null,
    "color_primary": "Brown",
    "color_secondary": null,
    "material": "Leather",
    "season": null,
    "usage_contexts": [],
    "formality": null,
    "status": null,
    "lifecycle_state": null,
    "remembered_last_used": null,
    "recorded_use_dates": [],
    "production_date": null,
    "acquired_on": null,
    "purchase_price": null,
    "acquisition_source": null,
    "provenance_type": null,
    "care_instructions": null,
    "last_cleaned_on": null,
    "last_repaired_on": null,
    "needs_repair": null,
    "condition_level": null,
    "condition_issues": [],
    "fit_notes": null,
    "alteration_notes": null,
    "notes": null,
    "summary": "The image appears to show a brown leather belt.",
    "warnings": []
  }
}"#,
            )
            .expect_err("wrong format should fail");

        assert!(matches!(error, AppError::InvalidArgument(_)));
        assert_eq!(
            error.to_string(),
            "invalid argument: item suggestion format must be `MWH_ITEM_SUGGESTION_V1`"
        );
    }

    #[tokio::test]
    async fn imported_external_item_suggestion_reports_actionable_invalid_json_error() {
        let sandbox = ServiceSandbox::new();
        let service = sandbox.service().await;

        let error = service
            .import_external_item_suggestion(
                "{format: \"MWH_ITEM_SUGGESTION_V1\", suggestion: {summary: \"Bad\"}}",
            )
            .expect_err("invalid json should fail");

        let message = error.to_string();
        assert!(message.contains("double-quoted keys and values"));
        assert!(message.contains("Parser detail"));
    }

    struct ServiceSandbox {
        root: PathBuf,
        data_dir: PathBuf,
    }

    impl ServiceSandbox {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);

            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let root = env::temp_dir().join(format!(
                "mywardrobehelper-service-test-{}-{}",
                std::process::id(),
                unique
            ));

            Self {
                data_dir: root.join("data"),
                root,
            }
        }

        async fn service(&self) -> WardrobeService {
            let config = AppConfig {
                host: DEFAULT_HOST.to_string(),
                port: DEFAULT_PORT,
                data_dir: self.data_dir.clone(),
                log_level: crate::infra::LogLevel::Info,
            };

            init_app(&config).await.expect("initialize database");
            open_context(config)
                .await
                .expect("open app context")
                .service
        }

        #[cfg(unix)]
        async fn service_with_fake_codex(&self, payload: &str) -> WardrobeService {
            let config = AppConfig {
                host: DEFAULT_HOST.to_string(),
                port: DEFAULT_PORT,
                data_dir: self.data_dir.clone(),
                log_level: crate::infra::LogLevel::Info,
            };

            init_app(&config).await.expect("initialize database");

            let layout = AppLayout::from_data_dir(config.data_dir.clone());
            let repository = SqliteWardrobeRepository::new(layout.database_file.clone());
            let script_path = write_fake_codex_script(&self.root, payload);

            WardrobeService::new(
                repository,
                MediaStorage::new(layout.root.clone()),
                CodexItemAnalyzer::with_command(layout.root.join("codex"), script_path),
                TrustedDeviceAuthority::new(&layout.root),
            )
        }
    }

    #[cfg(unix)]
    fn write_fake_codex_script(root: &Path, payload: &str) -> PathBuf {
        let script_path = root.join("fake-codex.sh");
        let script = format!(
            "#!/bin/sh\noutput=\"\"\nwhile [ \"$#\" -gt 0 ]; do\n  if [ \"$1\" = \"--help\" ]; then exit 0; fi\n  if [ \"$1\" = \"--output-last-message\" ]; then\n    output=\"$2\"\n    shift 2\n    continue\n  fi\n  shift\n done\nprintf '%s' '{}' > \"$output\"\n",
            payload.replace('\'', "'\"'\"'")
        );
        fs::write(&script_path, script).expect("write fake codex script");
        let mut permissions = fs::metadata(&script_path)
            .expect("script metadata")
            .permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&script_path, permissions).expect("chmod fake codex script");
        script_path
    }

    impl Drop for ServiceSandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}
