use std::path::PathBuf;

use sqlx::QueryBuilder;
use sqlx::{Connection, Row, SqliteConnection};

use crate::db;
use crate::domain::{
    HealthSnapshot, Item, ItemFilter, ItemMedia, Location, MoveItemInput, MoveItemResult, Movement,
    NewItem, NewItemMediaInput, NewLocation, NewPhysicalTag, NewTrip, NewTripItem, PhysicalTag,
    ResolvePhysicalTagInput, ResolvedPhysicalTag, Trip, TripItem, UpdateItemInput, UpdateTripInput,
    UpdateTripItemInput,
};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone)]
pub struct SqliteWardrobeRepository {
    database_file: PathBuf,
}

const ITEM_SELECT_COLUMNS: &str = "
    id, name, category, subcategory, brand, size, color_primary, color_secondary,
    material, season, usage_contexts_json, formality, status, lifecycle_state,
    current_location_id, remembered_last_used, recorded_use_dates_json, production_date,
    acquired_on, purchase_price, acquisition_source, provenance_type, care_instructions,
    last_cleaned_on, last_repaired_on, needs_repair, condition_level, condition_issues_json,
    fit_notes, alteration_notes, notes, created_at, updated_at
";

impl SqliteWardrobeRepository {
    pub fn new(database_file: PathBuf) -> Self {
        Self { database_file }
    }

    pub async fn create_item(&self, id: &str, input: &NewItem) -> AppResult<Item> {
        let mut connection = self.connect().await?;
        sqlx::query(
            "INSERT INTO items (
                id, name, category, subcategory, brand, size, color_primary, color_secondary,
                material, season, usage_contexts_json, formality, status, lifecycle_state,
                current_location_id, remembered_last_used, recorded_use_dates_json,
                production_date, acquired_on, purchase_price, acquisition_source,
                provenance_type, care_instructions, last_cleaned_on, last_repaired_on,
                needs_repair, condition_level, condition_issues_json, fit_notes,
                alteration_notes, notes
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(&input.name)
        .bind(&input.category)
        .bind(&input.subcategory)
        .bind(&input.brand)
        .bind(&input.size)
        .bind(&input.color_primary)
        .bind(&input.color_secondary)
        .bind(&input.material)
        .bind(&input.season)
        .bind(serialize_string_list(&input.usage_contexts))
        .bind(&input.formality)
        .bind(&input.status)
        .bind(&input.lifecycle_state)
        .bind(&input.current_location_id)
        .bind(&input.remembered_last_used)
        .bind(serialize_string_list(&input.recorded_use_dates))
        .bind(&input.production_date)
        .bind(&input.acquired_on)
        .bind(input.purchase_price)
        .bind(&input.acquisition_source)
        .bind(&input.provenance_type)
        .bind(&input.care_instructions)
        .bind(&input.last_cleaned_on)
        .bind(&input.last_repaired_on)
        .bind(input.needs_repair)
        .bind(&input.condition_level)
        .bind(serialize_string_list(&input.condition_issues))
        .bind(&input.fit_notes)
        .bind(&input.alteration_notes)
        .bind(&input.notes)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("insert item", error))?;

        self.get_item(id)
            .await?
            .ok_or_else(|| AppError::database("load item after insert", sqlx::Error::RowNotFound))
    }

    pub async fn list_items(&self) -> AppResult<Vec<Item>> {
        self.list_items_filtered(&ItemFilter::default()).await
    }

    pub async fn list_items_filtered(&self, filter: &ItemFilter) -> AppResult<Vec<Item>> {
        let mut connection = self.connect().await?;
        let mut query_builder =
            QueryBuilder::new(format!("SELECT {ITEM_SELECT_COLUMNS} FROM items"));

        let mut has_clause = false;
        if let Some(query) = non_empty(filter.query.as_deref()) {
            push_where(&mut query_builder, &mut has_clause);
            let like_query = format!("%{}%", query.to_lowercase());
            query_builder.push("(lower(name) LIKE ");
            query_builder.push_bind(like_query.clone());
            query_builder.push(" OR lower(category) LIKE ");
            query_builder.push_bind(like_query.clone());
            query_builder.push(" OR lower(brand) LIKE ");
            query_builder.push_bind(like_query.clone());
            query_builder.push(" OR lower(notes) LIKE ");
            query_builder.push_bind(like_query);
            query_builder.push(")");
        }

        push_optional_eq(
            &mut query_builder,
            &mut has_clause,
            "category",
            filter.category.as_deref(),
        );
        push_optional_eq(
            &mut query_builder,
            &mut has_clause,
            "brand",
            filter.brand.as_deref(),
        );
        push_optional_usage_context(
            &mut query_builder,
            &mut has_clause,
            filter.season.as_deref(),
        );
        push_optional_eq(
            &mut query_builder,
            &mut has_clause,
            "current_location_id",
            filter.current_location_id.as_deref(),
        );
        push_optional_eq(
            &mut query_builder,
            &mut has_clause,
            "status",
            filter.status.as_deref(),
        );

        query_builder.push(" ORDER BY created_at, id");

        let rows = query_builder
            .build()
            .fetch_all(&mut connection)
            .await
            .map_err(|error| AppError::database("list items", error))?;

        rows.into_iter()
            .map(map_item_row)
            .collect::<AppResult<Vec<_>>>()
    }

    pub async fn get_item(&self, id: &str) -> AppResult<Option<Item>> {
        let mut connection = self.connect().await?;
        let row = sqlx::query(&format!(
            "SELECT {ITEM_SELECT_COLUMNS} FROM items WHERE id = ?"
        ))
        .bind(id)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("get item", error))?;

        row.map(map_item_row).transpose()
    }

    pub async fn update_item(&self, item_id: &str, input: &UpdateItemInput) -> AppResult<Item> {
        let mut connection = self.connect().await?;
        sqlx::query(
            "UPDATE items
             SET name = ?, category = ?, subcategory = ?, brand = ?, size = ?, color_primary = ?,
                 color_secondary = ?, material = ?, season = ?, usage_contexts_json = ?,
                 formality = ?, status = ?, lifecycle_state = ?, current_location_id = ?,
                 remembered_last_used = ?, recorded_use_dates_json = ?, production_date = ?,
                 acquired_on = ?, purchase_price = ?, acquisition_source = ?, provenance_type = ?,
                 care_instructions = ?, last_cleaned_on = ?, last_repaired_on = ?,
                 needs_repair = ?, condition_level = ?, condition_issues_json = ?,
                 fit_notes = ?, alteration_notes = ?, notes = ?, updated_at = CURRENT_TIMESTAMP
             WHERE id = ?",
        )
        .bind(&input.name)
        .bind(&input.category)
        .bind(&input.subcategory)
        .bind(&input.brand)
        .bind(&input.size)
        .bind(&input.color_primary)
        .bind(&input.color_secondary)
        .bind(&input.material)
        .bind(&input.season)
        .bind(serialize_string_list(&input.usage_contexts))
        .bind(&input.formality)
        .bind(&input.status)
        .bind(&input.lifecycle_state)
        .bind(&input.current_location_id)
        .bind(&input.remembered_last_used)
        .bind(serialize_string_list(&input.recorded_use_dates))
        .bind(&input.production_date)
        .bind(&input.acquired_on)
        .bind(input.purchase_price)
        .bind(&input.acquisition_source)
        .bind(&input.provenance_type)
        .bind(&input.care_instructions)
        .bind(&input.last_cleaned_on)
        .bind(&input.last_repaired_on)
        .bind(input.needs_repair)
        .bind(&input.condition_level)
        .bind(serialize_string_list(&input.condition_issues))
        .bind(&input.fit_notes)
        .bind(&input.alteration_notes)
        .bind(&input.notes)
        .bind(item_id)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("update item", error))?;

        self.get_item(item_id)
            .await?
            .ok_or_else(|| AppError::database("load item after update", sqlx::Error::RowNotFound))
    }

    pub async fn add_item_media(
        &self,
        media_id: &str,
        item_id: &str,
        input: &NewItemMediaInput,
        relative_file_path: &str,
    ) -> AppResult<ItemMedia> {
        let mut connection = self.connect().await?;
        let next_sort_order = sqlx::query_scalar::<_, i64>(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM item_media WHERE item_id = ?",
        )
        .bind(item_id)
        .fetch_one(&mut connection)
        .await
        .map_err(|error| AppError::database("read next item media sort order", error))?;

        sqlx::query(
            "INSERT INTO item_media (
                id, item_id, media_kind, relative_file_path, original_filename, mime_type,
                file_size_bytes, duration_ms, width, height, caption, sort_order
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(media_id)
        .bind(item_id)
        .bind(&input.media_kind)
        .bind(relative_file_path)
        .bind(input.original_filename.as_deref().unwrap_or("upload.bin"))
        .bind(&input.mime_type)
        .bind(input.bytes.len() as i64)
        .bind(Option::<i64>::None)
        .bind(Option::<i64>::None)
        .bind(Option::<i64>::None)
        .bind(&input.caption)
        .bind(next_sort_order)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("insert item media", error))?;

        self.get_item_media(media_id).await?.ok_or_else(|| {
            AppError::database("load item media after insert", sqlx::Error::RowNotFound)
        })
    }

    pub async fn list_item_media(&self, item_id: &str) -> AppResult<Vec<ItemMedia>> {
        let mut connection = self.connect().await?;
        let rows = sqlx::query(
            "SELECT
                id, item_id, media_kind, relative_file_path, original_filename, mime_type,
                file_size_bytes, duration_ms, width, height, caption, sort_order, created_at
             FROM item_media
             WHERE item_id = ?
             ORDER BY sort_order, created_at, id",
        )
        .bind(item_id)
        .fetch_all(&mut connection)
        .await
        .map_err(|error| AppError::database("list item media", error))?;

        rows.into_iter()
            .map(map_item_media_row)
            .collect::<AppResult<Vec<_>>>()
    }

    pub async fn move_item(
        &self,
        movement_id: &str,
        item_id: &str,
        input: &MoveItemInput,
    ) -> AppResult<MoveItemResult> {
        let mut connection = self.connect().await?;
        let mut transaction = connection
            .begin()
            .await
            .map_err(|error| AppError::database("start item move transaction", error))?;

        let Some(current_item_row) = sqlx::query(&format!(
            "SELECT {ITEM_SELECT_COLUMNS} FROM items WHERE id = ?"
        ))
        .bind(item_id)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| AppError::database("load item before move", error))?
        else {
            return Err(AppError::invalid_argument(format!(
                "item `{item_id}` does not exist"
            )));
        };
        let current_item = map_item_row(current_item_row)?;

        if let Some(location_id) = &input.to_location_id {
            let location_exists = sqlx::query("SELECT 1 FROM locations WHERE id = ?")
                .bind(location_id)
                .fetch_optional(&mut *transaction)
                .await
                .map_err(|error| AppError::database("validate destination location", error))?
                .is_some();

            if !location_exists {
                return Err(AppError::invalid_argument(format!(
                    "location `{location_id}` does not exist"
                )));
            }
        }

        sqlx::query(
            "UPDATE items
             SET current_location_id = ?, updated_at = CURRENT_TIMESTAMP
             WHERE id = ?",
        )
        .bind(&input.to_location_id)
        .bind(item_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| AppError::database("update item location", error))?;

        sqlx::query(
            "INSERT INTO movements (id, item_id, from_location_id, to_location_id, reason, notes)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(movement_id)
        .bind(item_id)
        .bind(&current_item.current_location_id)
        .bind(&input.to_location_id)
        .bind(&input.reason)
        .bind(&input.notes)
        .execute(&mut *transaction)
        .await
        .map_err(|error| AppError::database("insert movement", error))?;

        let updated_item_row = sqlx::query(&format!(
            "SELECT {ITEM_SELECT_COLUMNS} FROM items WHERE id = ?"
        ))
        .bind(item_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| AppError::database("load item after move", error))?;
        let movement_row = sqlx::query(
            "SELECT id, item_id, from_location_id, to_location_id, reason, notes, moved_at
             FROM movements
             WHERE id = ?",
        )
        .bind(movement_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| AppError::database("load movement after insert", error))?;

        transaction
            .commit()
            .await
            .map_err(|error| AppError::database("commit item move transaction", error))?;

        Ok(MoveItemResult {
            item: map_item_row(updated_item_row)?,
            movement: map_movement_row(movement_row)?,
        })
    }

    pub async fn list_item_movements(&self, item_id: &str) -> AppResult<Vec<Movement>> {
        let mut connection = self.connect().await?;
        let rows = sqlx::query(
            "SELECT id, item_id, from_location_id, to_location_id, reason, notes, moved_at
             FROM movements
             WHERE item_id = ?
             ORDER BY moved_at DESC, id DESC",
        )
        .bind(item_id)
        .fetch_all(&mut connection)
        .await
        .map_err(|error| AppError::database("list item movements", error))?;

        rows.into_iter()
            .map(map_movement_row)
            .collect::<AppResult<Vec<_>>>()
    }

    pub async fn create_location(&self, id: &str, input: &NewLocation) -> AppResult<Location> {
        let mut connection = self.connect().await?;
        sqlx::query(
            "INSERT INTO locations (id, name, location_type, parent_id, notes)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(&input.name)
        .bind(&input.location_type)
        .bind(&input.parent_id)
        .bind(&input.notes)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("insert location", error))?;

        self.get_location(id).await?.ok_or_else(|| {
            AppError::database("load location after insert", sqlx::Error::RowNotFound)
        })
    }

    pub async fn list_locations(&self) -> AppResult<Vec<Location>> {
        let mut connection = self.connect().await?;
        let rows = sqlx::query(
            "SELECT id, name, location_type, parent_id, notes, created_at, updated_at
             FROM locations
             ORDER BY created_at, id",
        )
        .fetch_all(&mut connection)
        .await
        .map_err(|error| AppError::database("list locations", error))?;

        rows.into_iter()
            .map(map_location_row)
            .collect::<AppResult<Vec<_>>>()
    }

    pub async fn get_location(&self, id: &str) -> AppResult<Option<Location>> {
        let mut connection = self.connect().await?;
        let row = sqlx::query(
            "SELECT id, name, location_type, parent_id, notes, created_at, updated_at
             FROM locations
             WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("get location", error))?;

        row.map(map_location_row).transpose()
    }

    pub async fn create_trip(&self, id: &str, input: &NewTrip) -> AppResult<Trip> {
        let mut connection = self.connect().await?;
        sqlx::query(
            "INSERT INTO trips (
                id, name, destination, start_date, end_date, trip_type, luggage_type, notes
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(&input.name)
        .bind(&input.destination)
        .bind(&input.start_date)
        .bind(&input.end_date)
        .bind(&input.trip_type)
        .bind(&input.luggage_type)
        .bind(&input.notes)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("insert trip", error))?;

        self.get_trip(id)
            .await?
            .ok_or_else(|| AppError::database("load trip after insert", sqlx::Error::RowNotFound))
    }

    pub async fn list_trips(&self) -> AppResult<Vec<Trip>> {
        let mut connection = self.connect().await?;
        let rows = sqlx::query(
            "SELECT
                id, name, destination, start_date, end_date, trip_type, luggage_type, notes,
                created_at, updated_at
             FROM trips
             ORDER BY created_at, id",
        )
        .fetch_all(&mut connection)
        .await
        .map_err(|error| AppError::database("list trips", error))?;

        rows.into_iter()
            .map(map_trip_row)
            .collect::<AppResult<Vec<_>>>()
    }

    pub async fn get_trip(&self, id: &str) -> AppResult<Option<Trip>> {
        let mut connection = self.connect().await?;
        let row = sqlx::query(
            "SELECT
                id, name, destination, start_date, end_date, trip_type, luggage_type, notes,
                created_at, updated_at
             FROM trips
             WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("get trip", error))?;

        row.map(map_trip_row).transpose()
    }

    pub async fn update_trip(&self, trip_id: &str, input: &UpdateTripInput) -> AppResult<Trip> {
        let mut connection = self.connect().await?;
        sqlx::query(
            "UPDATE trips
             SET name = ?, destination = ?, start_date = ?, end_date = ?, trip_type = ?,
                 luggage_type = ?, notes = ?, updated_at = CURRENT_TIMESTAMP
             WHERE id = ?",
        )
        .bind(&input.name)
        .bind(&input.destination)
        .bind(&input.start_date)
        .bind(&input.end_date)
        .bind(&input.trip_type)
        .bind(&input.luggage_type)
        .bind(&input.notes)
        .bind(trip_id)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("update trip", error))?;

        self.get_trip(trip_id)
            .await?
            .ok_or_else(|| AppError::database("load trip after update", sqlx::Error::RowNotFound))
    }

    pub async fn add_trip_item(
        &self,
        trip_item_id: &str,
        trip_id: &str,
        input: &NewTripItem,
    ) -> AppResult<TripItem> {
        let mut connection = self.connect().await?;
        sqlx::query(
            "INSERT INTO trip_items (id, trip_id, item_id, planned_day, status, notes)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(trip_item_id)
        .bind(trip_id)
        .bind(&input.item_id)
        .bind(&input.planned_day)
        .bind(&input.status)
        .bind(&input.notes)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("insert trip item", error))?;

        self.get_trip_item(trip_item_id).await?.ok_or_else(|| {
            AppError::database("load trip item after insert", sqlx::Error::RowNotFound)
        })
    }

    pub async fn list_trip_items(&self, trip_id: &str) -> AppResult<Vec<TripItem>> {
        let mut connection = self.connect().await?;
        let rows = sqlx::query(
            "SELECT
                trip_items.id, trip_items.trip_id, trip_items.item_id, items.name AS item_name,
                trip_items.planned_day, trip_items.status, trip_items.notes
             FROM trip_items
             INNER JOIN items ON items.id = trip_items.item_id
             WHERE trip_items.trip_id = ?
             ORDER BY trip_items.id",
        )
        .bind(trip_id)
        .fetch_all(&mut connection)
        .await
        .map_err(|error| AppError::database("list trip items", error))?;

        rows.into_iter()
            .map(map_trip_item_row)
            .collect::<AppResult<Vec<_>>>()
    }

    pub async fn update_trip_item(
        &self,
        trip_id: &str,
        trip_item_id: &str,
        input: &UpdateTripItemInput,
    ) -> AppResult<TripItem> {
        let mut connection = self.connect().await?;
        sqlx::query(
            "UPDATE trip_items
             SET planned_day = ?, status = ?, notes = ?
             WHERE id = ? AND trip_id = ?",
        )
        .bind(&input.planned_day)
        .bind(&input.status)
        .bind(&input.notes)
        .bind(trip_item_id)
        .bind(trip_id)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("update trip item", error))?;

        self.get_trip_item(trip_item_id).await?.ok_or_else(|| {
            AppError::database("load trip item after update", sqlx::Error::RowNotFound)
        })
    }

    pub async fn delete_trip_item(&self, trip_id: &str, trip_item_id: &str) -> AppResult<()> {
        let mut connection = self.connect().await?;
        sqlx::query("DELETE FROM trip_items WHERE id = ? AND trip_id = ?")
            .bind(trip_item_id)
            .bind(trip_id)
            .execute(&mut connection)
            .await
            .map_err(|error| AppError::database("delete trip item", error))?;

        Ok(())
    }

    pub async fn create_physical_tag(
        &self,
        tag_id: &str,
        input: &NewPhysicalTag,
    ) -> AppResult<PhysicalTag> {
        let mut connection = self.connect().await?;
        sqlx::query(
            "INSERT INTO physical_tags (
                id, tag_type, external_identifier, label, bound_entity_type, bound_entity_id, notes
             ) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(tag_id)
        .bind(&input.tag_type)
        .bind(&input.external_identifier)
        .bind(&input.label)
        .bind(&input.bound_entity_type)
        .bind(&input.bound_entity_id)
        .bind(&input.notes)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("insert physical tag", error))?;

        self.get_physical_tag(tag_id).await?.ok_or_else(|| {
            AppError::database("load physical tag after insert", sqlx::Error::RowNotFound)
        })
    }

    pub async fn list_physical_tags(&self) -> AppResult<Vec<PhysicalTag>> {
        let mut connection = self.connect().await?;
        let rows = sqlx::query(
            "SELECT
                id, tag_type, external_identifier, label, bound_entity_type, bound_entity_id,
                notes, created_at, updated_at
             FROM physical_tags
             ORDER BY created_at, id",
        )
        .fetch_all(&mut connection)
        .await
        .map_err(|error| AppError::database("list physical tags", error))?;

        rows.into_iter()
            .map(map_physical_tag_row)
            .collect::<AppResult<Vec<_>>>()
    }

    pub async fn get_physical_tag(&self, id: &str) -> AppResult<Option<PhysicalTag>> {
        let mut connection = self.connect().await?;
        let row = sqlx::query(
            "SELECT
                id, tag_type, external_identifier, label, bound_entity_type, bound_entity_id,
                notes, created_at, updated_at
             FROM physical_tags
             WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("get physical tag", error))?;

        row.map(map_physical_tag_row).transpose()
    }

    pub async fn update_physical_tag(
        &self,
        tag_id: &str,
        input: &crate::domain::UpdatePhysicalTagInput,
    ) -> AppResult<PhysicalTag> {
        let mut connection = self.connect().await?;
        sqlx::query(
            "UPDATE physical_tags
             SET tag_type = ?, external_identifier = ?, label = ?, bound_entity_type = ?,
                 bound_entity_id = ?, notes = ?, updated_at = CURRENT_TIMESTAMP
             WHERE id = ?",
        )
        .bind(&input.tag_type)
        .bind(&input.external_identifier)
        .bind(&input.label)
        .bind(&input.bound_entity_type)
        .bind(&input.bound_entity_id)
        .bind(&input.notes)
        .bind(tag_id)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("update physical tag", error))?;

        self.get_physical_tag(tag_id).await?.ok_or_else(|| {
            AppError::database("load physical tag after update", sqlx::Error::RowNotFound)
        })
    }

    pub async fn delete_physical_tag(&self, tag_id: &str) -> AppResult<()> {
        let mut connection = self.connect().await?;
        sqlx::query("DELETE FROM physical_tags WHERE id = ?")
            .bind(tag_id)
            .execute(&mut connection)
            .await
            .map_err(|error| AppError::database("delete physical tag", error))?;

        Ok(())
    }

    pub async fn resolve_physical_tag(
        &self,
        input: &ResolvePhysicalTagInput,
    ) -> AppResult<Option<ResolvedPhysicalTag>> {
        let mut connection = self.connect().await?;
        let row = sqlx::query(
            "SELECT
                id, tag_type, external_identifier, label, bound_entity_type, bound_entity_id,
                notes, created_at, updated_at
             FROM physical_tags
             WHERE tag_type = ? AND external_identifier = ?",
        )
        .bind(&input.tag_type)
        .bind(&input.external_identifier)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("resolve physical tag", error))?;

        let Some(row) = row else {
            return Ok(None);
        };

        let tag = map_physical_tag_row(row)?;
        let entity_name = self
            .get_bound_entity_name(&tag.bound_entity_type, &tag.bound_entity_id)
            .await?;

        Ok(Some(ResolvedPhysicalTag { tag, entity_name }))
    }

    pub async fn health_snapshot(&self) -> AppResult<HealthSnapshot> {
        let mut connection = self.connect().await?;

        let item_count = count_rows(&mut connection, "items").await?;
        let location_count = count_rows(&mut connection, "locations").await?;
        let trip_count = count_rows(&mut connection, "trips").await?;

        Ok(HealthSnapshot {
            item_count,
            location_count,
            trip_count,
        })
    }

    async fn connect(&self) -> AppResult<SqliteConnection> {
        db::open_connection(&self.database_file).await
    }

    async fn get_trip_item(&self, id: &str) -> AppResult<Option<TripItem>> {
        let mut connection = self.connect().await?;
        let row = sqlx::query(
            "SELECT
                trip_items.id, trip_items.trip_id, trip_items.item_id, items.name AS item_name,
                trip_items.planned_day, trip_items.status, trip_items.notes
             FROM trip_items
             INNER JOIN items ON items.id = trip_items.item_id
             WHERE trip_items.id = ?",
        )
        .bind(id)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("get trip item", error))?;

        row.map(map_trip_item_row).transpose()
    }

    async fn get_item_media(&self, id: &str) -> AppResult<Option<ItemMedia>> {
        let mut connection = self.connect().await?;
        let row = sqlx::query(
            "SELECT
                id, item_id, media_kind, relative_file_path, original_filename, mime_type,
                file_size_bytes, duration_ms, width, height, caption, sort_order, created_at
             FROM item_media
             WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("get item media", error))?;

        row.map(map_item_media_row).transpose()
    }

    async fn get_bound_entity_name(
        &self,
        entity_type: &str,
        entity_id: &str,
    ) -> AppResult<Option<String>> {
        let mut connection = self.connect().await?;

        match entity_type {
            "item" => sqlx::query_scalar::<_, String>("SELECT name FROM items WHERE id = ?")
                .bind(entity_id)
                .fetch_optional(&mut connection)
                .await
                .map_err(|error| AppError::database("read bound item name", error)),
            "location" => {
                sqlx::query_scalar::<_, String>("SELECT name FROM locations WHERE id = ?")
                    .bind(entity_id)
                    .fetch_optional(&mut connection)
                    .await
                    .map_err(|error| AppError::database("read bound location name", error))
            }
            _ => Ok(None),
        }
    }
}

fn map_item_row(row: sqlx::sqlite::SqliteRow) -> AppResult<Item> {
    let season: Option<String> = row
        .try_get("season")
        .map_err(|error| AppError::database("read item.season", error))?;
    let mut usage_contexts = parse_string_list(
        row.try_get::<String, _>("usage_contexts_json")
            .map_err(|error| AppError::database("read item.usage_contexts_json", error))?,
    )?;
    if usage_contexts.is_empty()
        && let Some(existing_season) = season.as_deref().filter(|value| !value.trim().is_empty())
    {
        usage_contexts.push(existing_season.to_string());
    }

    let recorded_use_dates = parse_string_list(
        row.try_get::<String, _>("recorded_use_dates_json")
            .map_err(|error| AppError::database("read item.recorded_use_dates_json", error))?,
    )?;
    let last_used_on = recorded_use_dates.iter().max().cloned();
    let wear_count = recorded_use_dates.len() as i64;
    let purchase_price: Option<f64> = row
        .try_get("purchase_price")
        .map_err(|error| AppError::database("read item.purchase_price", error))?;
    let cost_per_wear = purchase_price.and_then(|value| {
        if wear_count > 0 {
            Some(value / wear_count as f64)
        } else {
            None
        }
    });

    Ok(Item {
        id: row
            .try_get("id")
            .map_err(|error| AppError::database("read item.id", error))?,
        name: row
            .try_get("name")
            .map_err(|error| AppError::database("read item.name", error))?,
        category: row
            .try_get("category")
            .map_err(|error| AppError::database("read item.category", error))?,
        subcategory: row
            .try_get("subcategory")
            .map_err(|error| AppError::database("read item.subcategory", error))?,
        brand: row
            .try_get("brand")
            .map_err(|error| AppError::database("read item.brand", error))?,
        size: row
            .try_get("size")
            .map_err(|error| AppError::database("read item.size", error))?,
        color_primary: row
            .try_get("color_primary")
            .map_err(|error| AppError::database("read item.color_primary", error))?,
        color_secondary: row
            .try_get("color_secondary")
            .map_err(|error| AppError::database("read item.color_secondary", error))?,
        material: row
            .try_get("material")
            .map_err(|error| AppError::database("read item.material", error))?,
        season,
        usage_contexts,
        formality: row
            .try_get("formality")
            .map_err(|error| AppError::database("read item.formality", error))?,
        status: row
            .try_get("status")
            .map_err(|error| AppError::database("read item.status", error))?,
        lifecycle_state: row
            .try_get("lifecycle_state")
            .map_err(|error| AppError::database("read item.lifecycle_state", error))?,
        current_location_id: row
            .try_get("current_location_id")
            .map_err(|error| AppError::database("read item.current_location_id", error))?,
        remembered_last_used: row
            .try_get("remembered_last_used")
            .map_err(|error| AppError::database("read item.remembered_last_used", error))?,
        recorded_use_dates,
        last_used_on,
        wear_count,
        production_date: row
            .try_get("production_date")
            .map_err(|error| AppError::database("read item.production_date", error))?,
        acquired_on: row
            .try_get("acquired_on")
            .map_err(|error| AppError::database("read item.acquired_on", error))?,
        purchase_price,
        cost_per_wear,
        acquisition_source: row
            .try_get("acquisition_source")
            .map_err(|error| AppError::database("read item.acquisition_source", error))?,
        provenance_type: row
            .try_get("provenance_type")
            .map_err(|error| AppError::database("read item.provenance_type", error))?,
        care_instructions: row
            .try_get("care_instructions")
            .map_err(|error| AppError::database("read item.care_instructions", error))?,
        last_cleaned_on: row
            .try_get("last_cleaned_on")
            .map_err(|error| AppError::database("read item.last_cleaned_on", error))?,
        last_repaired_on: row
            .try_get("last_repaired_on")
            .map_err(|error| AppError::database("read item.last_repaired_on", error))?,
        needs_repair: row
            .try_get("needs_repair")
            .map_err(|error| AppError::database("read item.needs_repair", error))?,
        condition_level: row
            .try_get("condition_level")
            .map_err(|error| AppError::database("read item.condition_level", error))?,
        condition_issues: parse_string_list(
            row.try_get::<String, _>("condition_issues_json")
                .map_err(|error| AppError::database("read item.condition_issues_json", error))?,
        )?,
        fit_notes: row
            .try_get("fit_notes")
            .map_err(|error| AppError::database("read item.fit_notes", error))?,
        alteration_notes: row
            .try_get("alteration_notes")
            .map_err(|error| AppError::database("read item.alteration_notes", error))?,
        notes: row
            .try_get("notes")
            .map_err(|error| AppError::database("read item.notes", error))?,
        created_at: row
            .try_get("created_at")
            .map_err(|error| AppError::database("read item.created_at", error))?,
        updated_at: row
            .try_get("updated_at")
            .map_err(|error| AppError::database("read item.updated_at", error))?,
    })
}

fn map_location_row(row: sqlx::sqlite::SqliteRow) -> AppResult<Location> {
    Ok(Location {
        id: row
            .try_get("id")
            .map_err(|error| AppError::database("read location.id", error))?,
        name: row
            .try_get("name")
            .map_err(|error| AppError::database("read location.name", error))?,
        location_type: row
            .try_get("location_type")
            .map_err(|error| AppError::database("read location.location_type", error))?,
        parent_id: row
            .try_get("parent_id")
            .map_err(|error| AppError::database("read location.parent_id", error))?,
        notes: row
            .try_get("notes")
            .map_err(|error| AppError::database("read location.notes", error))?,
        created_at: row
            .try_get("created_at")
            .map_err(|error| AppError::database("read location.created_at", error))?,
        updated_at: row
            .try_get("updated_at")
            .map_err(|error| AppError::database("read location.updated_at", error))?,
    })
}

fn map_item_media_row(row: sqlx::sqlite::SqliteRow) -> AppResult<ItemMedia> {
    Ok(ItemMedia {
        id: row
            .try_get("id")
            .map_err(|error| AppError::database("read item_media.id", error))?,
        item_id: row
            .try_get("item_id")
            .map_err(|error| AppError::database("read item_media.item_id", error))?,
        media_kind: row
            .try_get("media_kind")
            .map_err(|error| AppError::database("read item_media.media_kind", error))?,
        relative_file_path: row
            .try_get("relative_file_path")
            .map_err(|error| AppError::database("read item_media.relative_file_path", error))?,
        original_filename: row
            .try_get("original_filename")
            .map_err(|error| AppError::database("read item_media.original_filename", error))?,
        mime_type: row
            .try_get("mime_type")
            .map_err(|error| AppError::database("read item_media.mime_type", error))?,
        file_size_bytes: row
            .try_get("file_size_bytes")
            .map_err(|error| AppError::database("read item_media.file_size_bytes", error))?,
        duration_ms: row
            .try_get("duration_ms")
            .map_err(|error| AppError::database("read item_media.duration_ms", error))?,
        width: row
            .try_get("width")
            .map_err(|error| AppError::database("read item_media.width", error))?,
        height: row
            .try_get("height")
            .map_err(|error| AppError::database("read item_media.height", error))?,
        caption: row
            .try_get("caption")
            .map_err(|error| AppError::database("read item_media.caption", error))?,
        sort_order: row
            .try_get("sort_order")
            .map_err(|error| AppError::database("read item_media.sort_order", error))?,
        created_at: row
            .try_get("created_at")
            .map_err(|error| AppError::database("read item_media.created_at", error))?,
    })
}

fn map_trip_row(row: sqlx::sqlite::SqliteRow) -> AppResult<Trip> {
    Ok(Trip {
        id: row
            .try_get("id")
            .map_err(|error| AppError::database("read trip.id", error))?,
        name: row
            .try_get("name")
            .map_err(|error| AppError::database("read trip.name", error))?,
        destination: row
            .try_get("destination")
            .map_err(|error| AppError::database("read trip.destination", error))?,
        start_date: row
            .try_get("start_date")
            .map_err(|error| AppError::database("read trip.start_date", error))?,
        end_date: row
            .try_get("end_date")
            .map_err(|error| AppError::database("read trip.end_date", error))?,
        trip_type: row
            .try_get("trip_type")
            .map_err(|error| AppError::database("read trip.trip_type", error))?,
        luggage_type: row
            .try_get("luggage_type")
            .map_err(|error| AppError::database("read trip.luggage_type", error))?,
        notes: row
            .try_get("notes")
            .map_err(|error| AppError::database("read trip.notes", error))?,
        created_at: row
            .try_get("created_at")
            .map_err(|error| AppError::database("read trip.created_at", error))?,
        updated_at: row
            .try_get("updated_at")
            .map_err(|error| AppError::database("read trip.updated_at", error))?,
    })
}

fn map_movement_row(row: sqlx::sqlite::SqliteRow) -> AppResult<Movement> {
    Ok(Movement {
        id: row
            .try_get("id")
            .map_err(|error| AppError::database("read movement.id", error))?,
        item_id: row
            .try_get("item_id")
            .map_err(|error| AppError::database("read movement.item_id", error))?,
        from_location_id: row
            .try_get("from_location_id")
            .map_err(|error| AppError::database("read movement.from_location_id", error))?,
        to_location_id: row
            .try_get("to_location_id")
            .map_err(|error| AppError::database("read movement.to_location_id", error))?,
        reason: row
            .try_get("reason")
            .map_err(|error| AppError::database("read movement.reason", error))?,
        notes: row
            .try_get("notes")
            .map_err(|error| AppError::database("read movement.notes", error))?,
        moved_at: row
            .try_get("moved_at")
            .map_err(|error| AppError::database("read movement.moved_at", error))?,
    })
}

fn map_trip_item_row(row: sqlx::sqlite::SqliteRow) -> AppResult<TripItem> {
    Ok(TripItem {
        id: row
            .try_get("id")
            .map_err(|error| AppError::database("read trip_item.id", error))?,
        trip_id: row
            .try_get("trip_id")
            .map_err(|error| AppError::database("read trip_item.trip_id", error))?,
        item_id: row
            .try_get("item_id")
            .map_err(|error| AppError::database("read trip_item.item_id", error))?,
        item_name: row
            .try_get("item_name")
            .map_err(|error| AppError::database("read trip_item.item_name", error))?,
        planned_day: row
            .try_get("planned_day")
            .map_err(|error| AppError::database("read trip_item.planned_day", error))?,
        status: row
            .try_get("status")
            .map_err(|error| AppError::database("read trip_item.status", error))?,
        notes: row
            .try_get("notes")
            .map_err(|error| AppError::database("read trip_item.notes", error))?,
    })
}

fn map_physical_tag_row(row: sqlx::sqlite::SqliteRow) -> AppResult<PhysicalTag> {
    Ok(PhysicalTag {
        id: row
            .try_get("id")
            .map_err(|error| AppError::database("read physical_tag.id", error))?,
        tag_type: row
            .try_get("tag_type")
            .map_err(|error| AppError::database("read physical_tag.tag_type", error))?,
        external_identifier: row
            .try_get("external_identifier")
            .map_err(|error| AppError::database("read physical_tag.external_identifier", error))?,
        label: row
            .try_get("label")
            .map_err(|error| AppError::database("read physical_tag.label", error))?,
        bound_entity_type: row
            .try_get("bound_entity_type")
            .map_err(|error| AppError::database("read physical_tag.bound_entity_type", error))?,
        bound_entity_id: row
            .try_get("bound_entity_id")
            .map_err(|error| AppError::database("read physical_tag.bound_entity_id", error))?,
        notes: row
            .try_get("notes")
            .map_err(|error| AppError::database("read physical_tag.notes", error))?,
        created_at: row
            .try_get("created_at")
            .map_err(|error| AppError::database("read physical_tag.created_at", error))?,
        updated_at: row
            .try_get("updated_at")
            .map_err(|error| AppError::database("read physical_tag.updated_at", error))?,
    })
}

fn push_where(query_builder: &mut QueryBuilder<'_, sqlx::Sqlite>, has_clause: &mut bool) {
    if *has_clause {
        query_builder.push(" AND ");
    } else {
        query_builder.push(" WHERE ");
        *has_clause = true;
    }
}

fn push_optional_eq(
    query_builder: &mut QueryBuilder<'_, sqlx::Sqlite>,
    has_clause: &mut bool,
    column: &str,
    value: Option<&str>,
) {
    if let Some(value) = non_empty(value) {
        push_where(query_builder, has_clause);
        query_builder.push(column);
        query_builder.push(" = ");
        query_builder.push_bind(value.to_string());
    }
}

fn push_optional_usage_context(
    query_builder: &mut QueryBuilder<'_, sqlx::Sqlite>,
    has_clause: &mut bool,
    value: Option<&str>,
) {
    if let Some(value) = non_empty(value) {
        let lowered = value.to_lowercase();
        let json_like = format!("%\"{}\"%", lowered);
        push_where(query_builder, has_clause);
        query_builder.push("(lower(season) = ");
        query_builder.push_bind(lowered.clone());
        query_builder.push(" OR lower(usage_contexts_json) LIKE ");
        query_builder.push_bind(json_like);
        query_builder.push(")");
    }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn serialize_string_list(values: &[String]) -> String {
    serde_json::to_string(values).unwrap_or_else(|_| "[]".to_string())
}

fn parse_string_list(raw: String) -> AppResult<Vec<String>> {
    match serde_json::from_str::<Vec<String>>(&raw) {
        Ok(values) => Ok(values
            .into_iter()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .collect()),
        Err(error) => {
            if raw.trim().is_empty() {
                Ok(Vec::new())
            } else {
                Err(AppError::config(format!(
                    "parse stored item JSON array `{raw}`: {error}"
                )))
            }
        }
    }
}

async fn count_rows(connection: &mut SqliteConnection, table_name: &str) -> AppResult<i64> {
    let query = format!("SELECT COUNT(*) AS count FROM {table_name}");
    sqlx::query_scalar::<_, i64>(&query)
        .fetch_one(connection)
        .await
        .map_err(|error| AppError::database(format!("count rows in {table_name}"), error))
}
