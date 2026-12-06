use std::path::PathBuf;

use sqlx::QueryBuilder;
use sqlx::{Connection, Row, Sqlite, SqliteConnection, Transaction};

use crate::db;
use crate::domain::{
    DeviceSession, HealthSnapshot, Item, ItemFilter, ItemMedia, Location, MoveItemInput,
    MoveItemResult, Movement, NewItem, NewLocation, NewPhysicalTag, NewTrip, NewTripItem,
    PairingApproval, PhysicalTag, ResolvePhysicalTagInput, ResolvedPhysicalTag, Trip, TripItem,
    TrustedDevice, UpdateItemInput, UpdateTripInput, UpdateTripItemInput,
};
use crate::error::{AppError, AppResult, ITEM_MISSING, LOCATION_MISSING, TRIP_MISSING};

#[derive(Debug, Clone)]
pub struct SqliteWardrobeRepository {
    database_file: PathBuf,
}

pub(crate) struct DeviceSessionRecord {
    pub(crate) session: DeviceSession,
    pub(crate) device_status: String,
    pub(crate) unexpired: bool,
}

const DEVICE_SESSION_COLUMNS: &str = "
    id, device_id, status, transport_kind, transport_address, started_at,
    last_heartbeat_at, expires_at, ended_at, end_reason
";
const DEVICE_SESSION_UNEXPIRED: &str = "
    expires_at > CURRENT_TIMESTAMP
    AND coalesce(datetime(started_at, '+24 hours'), '') > CURRENT_TIMESTAMP
";
const DEVICE_SESSION_ACTIVE: &str = "
    status = 'active'
    AND EXISTS (SELECT 1 FROM trusted_devices
                WHERE id = device_sessions.device_id AND status = 'active')
";

pub(crate) struct ItemMediaListing {
    connection: SqliteConnection,
    item_id: String,
    previous: Option<(i64, String, String)>,
}

impl ItemMediaListing {
    pub(crate) async fn next(&mut self) -> AppResult<Option<ItemMedia>> {
        let (sort_order, created_at, id) = match &self.previous {
            Some((sort_order, created_at, id)) => {
                (Some(*sort_order), created_at.as_str(), id.as_str())
            }
            None => (None, "", ""),
        };
        let row = sqlx::query(
            "SELECT id, item_id, media_kind, relative_file_path, original_filename, mime_type,
                    file_size_bytes, duration_ms, width, height, caption, sort_order, created_at
             FROM item_media WHERE id = (
                SELECT id FROM item_media
                WHERE item_id = ? AND (? IS NULL OR (sort_order, created_at, id) > (?, ?, ?))
                ORDER BY sort_order, created_at, id LIMIT 1
             )",
        )
        .bind(&self.item_id)
        .bind(sort_order)
        .bind(sort_order)
        .bind(created_at)
        .bind(id)
        .fetch_optional(&mut self.connection)
        .await
        .map_err(|error| AppError::database("stream item media row", error))?;
        let media = row.map(map_item_media_row).transpose()?;
        if let Some(media) = &media {
            self.previous = Some((media.sort_order, media.created_at.clone(), media.id.clone()));
        }
        Ok(media)
    }
}

pub(crate) struct MediaAttachment<'a> {
    pub(crate) id: &'a str,
    pub(crate) item_id: &'a str,
    pub(crate) media_kind: &'a str,
    pub(crate) relative_file_path: &'a str,
    pub(crate) original_filename: &'a str,
    pub(crate) mime_type: &'a str,
    pub(crate) file_size_bytes: i64,
    pub(crate) caption: Option<&'a str>,
    pub(crate) sort_order: i64,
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
        Self::create_item_on(&mut self.connect().await?, id, input).await
    }

    pub(crate) async fn create_item_on(
        connection: &mut SqliteConnection,
        id: &str,
        input: &NewItem,
    ) -> AppResult<Item> {
        let row = sqlx::query(static_sql(&[
            "INSERT INTO items (
                id, name, category, subcategory, brand, size, color_primary, color_secondary,
                material, season, usage_contexts_json, formality, status, lifecycle_state,
                current_location_id, remembered_last_used, recorded_use_dates_json,
                production_date, acquired_on, purchase_price, acquisition_source,
                provenance_type, care_instructions, last_cleaned_on, last_repaired_on,
                needs_repair, condition_level, condition_issues_json, fit_notes,
                alteration_notes, notes
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             RETURNING ",
            ITEM_SELECT_COLUMNS
        ]))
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
        .fetch_one(connection)
        .await
        .map_err(|error| location_constraint_error("insert item", error))?;
        map_item_row(row)
    }

    pub async fn list_items(&self) -> AppResult<Vec<Item>> {
        self.list_items_filtered(&ItemFilter::default()).await
    }

    pub async fn list_items_filtered(&self, filter: &ItemFilter) -> AppResult<Vec<Item>> {
        let mut connection = self.connect().await?;
        let mut query_builder = QueryBuilder::new("SELECT ");
        query_builder.push(ITEM_SELECT_COLUMNS).push(" FROM items");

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
        Self::get_item_on(&mut self.connect().await?, id).await
    }

    pub(crate) async fn get_item_on(
        connection: &mut SqliteConnection,
        id: &str,
    ) -> AppResult<Option<Item>> {
        let row = sqlx::query(static_sql(&[
            "SELECT ",
            ITEM_SELECT_COLUMNS,
            " FROM items WHERE id = ?",
        ]))
        .bind(id)
        .fetch_optional(connection)
        .await
        .map_err(|error| AppError::database("get item", error))?;

        row.map(map_item_row).transpose()
    }

    pub async fn update_item(&self, item_id: &str, input: &UpdateItemInput) -> AppResult<Item> {
        Self::update_item_on(&mut self.connect().await?, item_id, input, None)
            .await?
            .ok_or_else(|| AppError::database("load item after update", sqlx::Error::RowNotFound))
    }

    pub(crate) async fn update_item_on(
        connection: &mut SqliteConnection,
        item_id: &str,
        input: &UpdateItemInput,
        previous: Option<&UpdateItemInput>,
    ) -> AppResult<Option<Item>> {
        let row = sqlx::query(static_sql(&[
            "UPDATE items
             SET name = ?, category = ?, subcategory = ?, brand = ?, size = ?, color_primary = ?,
                 color_secondary = ?, material = ?, season = ?, usage_contexts_json = coalesce(?, usage_contexts_json),
                 formality = ?, status = ?, lifecycle_state = ?, current_location_id = ?,
                 remembered_last_used = ?, recorded_use_dates_json = coalesce(?, recorded_use_dates_json),
                 production_date = ?,
                 acquired_on = ?, purchase_price = ?, acquisition_source = ?, provenance_type = ?,
                 care_instructions = ?, last_cleaned_on = ?, last_repaired_on = ?,
                 needs_repair = ?, condition_level = ?, condition_issues_json = coalesce(?, condition_issues_json),
                 fit_notes = ?, alteration_notes = ?, notes = ?, updated_at = CURRENT_TIMESTAMP
             WHERE id = ?
             RETURNING ",
            ITEM_SELECT_COLUMNS
        ]))
        .bind(&input.name)
        .bind(&input.category)
        .bind(&input.subcategory)
        .bind(&input.brand)
        .bind(&input.size)
        .bind(&input.color_primary)
        .bind(&input.color_secondary)
        .bind(&input.material)
        .bind(&input.season)
        .bind(changed_string_list(&input.usage_contexts, previous.map(|item| item.usage_contexts.as_slice())))
        .bind(&input.formality)
        .bind(&input.status)
        .bind(&input.lifecycle_state)
        .bind(&input.current_location_id)
        .bind(&input.remembered_last_used)
        .bind(changed_string_list(&input.recorded_use_dates, previous.map(|item| item.recorded_use_dates.as_slice())))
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
        .bind(changed_string_list(&input.condition_issues, previous.map(|item| item.condition_issues.as_slice())))
        .bind(&input.fit_notes)
        .bind(&input.alteration_notes)
        .bind(&input.notes)
        .bind(item_id)
        .fetch_optional(connection)
        .await
        .map_err(|error| location_constraint_error("update item", error))?;
        row.map(map_item_row).transpose()
    }

    pub(crate) async fn begin_media_attachment(
        connection: &mut SqliteConnection,
    ) -> AppResult<Transaction<'_, Sqlite>> {
        connection
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|error| AppError::database("begin media attachment", error))
    }

    pub(crate) async fn commit_media_attachment(
        transaction: Transaction<'_, Sqlite>,
    ) -> AppResult<()> {
        transaction
            .commit()
            .await
            .map_err(|error| AppError::database("commit media attachment", error))
    }

    pub(crate) async fn item_exists_on(
        connection: &mut SqliteConnection,
        item_id: &str,
    ) -> AppResult<bool> {
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM items WHERE id = ?)")
            .bind(item_id)
            .fetch_one(connection)
            .await
            .map_err(|error| AppError::database("verify media parent item", error))
    }

    pub(crate) async fn next_media_sort_order_on(
        connection: &mut SqliteConnection,
        item_id: &str,
    ) -> AppResult<i64> {
        sqlx::query_scalar(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM item_media WHERE item_id = ?",
        )
        .bind(item_id)
        .fetch_one(connection)
        .await
        .map_err(|error| AppError::database("read next item media sort order", error))
    }

    pub(crate) async fn insert_media_on(
        connection: &mut SqliteConnection,
        media: &MediaAttachment<'_>,
    ) -> AppResult<String> {
        // RETURNING one timestamp both confirms the insertion and avoids loading the shared caption.
        sqlx::query_scalar(
            "INSERT INTO item_media (
                id, item_id, media_kind, relative_file_path, original_filename, mime_type,
                file_size_bytes, caption, sort_order
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             RETURNING created_at",
        )
        .bind(media.id)
        .bind(media.item_id)
        .bind(media.media_kind)
        .bind(media.relative_file_path)
        .bind(media.original_filename)
        .bind(media.mime_type)
        .bind(media.file_size_bytes)
        .bind(media.caption)
        .bind(media.sort_order)
        .fetch_one(connection)
        .await
        .map_err(|error| AppError::database("insert item media", error))
    }

    pub(crate) async fn media_owner_by_relative_path(
        &self,
        relative_path: &str,
    ) -> AppResult<Option<String>> {
        let mut connection = self.connect().await?;
        sqlx::query_scalar(
            "SELECT media.item_id FROM item_media AS media
             INNER JOIN items ON items.id = media.item_id
             WHERE media.relative_file_path = ? COLLATE BINARY",
        )
        .bind(relative_path)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("resolve committed media path", error))
    }

    pub(crate) async fn committed_media_after_error(
        &self,
        expected: &[ItemMedia],
    ) -> AppResult<Vec<(String, String)>> {
        let mut connection = self.connect().await?;
        let mut query =
            QueryBuilder::new("SELECT id, relative_file_path FROM item_media WHERE id IN (");
        let mut ids = query.separated(", ");
        for entry in expected {
            ids.push_bind(&entry.id);
        }
        ids.push_unseparated(")");
        query
            .build_query_as()
            .fetch_all(&mut connection)
            .await
            .map_err(|error| AppError::database("confirm media rows after commit error", error))
    }

    pub(crate) async fn start_item_media_listing(
        &self,
        item_id: &str,
    ) -> AppResult<Option<ItemMediaListing>> {
        let mut connection = self.connect().await?;
        // The cursor owns the connection and releases this read snapshot when the stream drops.
        sqlx::query("BEGIN DEFERRED")
            .execute(&mut connection)
            .await
            .map_err(|error| AppError::database("begin streaming item media", error))?;
        if !Self::item_exists_on(&mut connection, item_id).await? {
            return Ok(None);
        }
        Ok(Some(ItemMediaListing {
            connection,
            item_id: item_id.into(),
            previous: None,
        }))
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

    pub async fn get_item_media_for_item(
        &self,
        item_id: &str,
        media_id: &str,
    ) -> AppResult<Option<ItemMedia>> {
        let mut connection = self.connect().await?;
        let row = sqlx::query(
            "SELECT
                id, item_id, media_kind, relative_file_path, original_filename, mime_type,
                file_size_bytes, duration_ms, width, height, caption, sort_order, created_at
             FROM item_media
             WHERE id = ? AND item_id = ?",
        )
        .bind(media_id)
        .bind(item_id)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("get item media for item", error))?;

        row.map(map_item_media_row).transpose()
    }

    pub(crate) async fn item_media_paths_on(
        connection: &mut SqliteConnection,
        item_id: &str,
    ) -> AppResult<Vec<String>> {
        sqlx::query_scalar("SELECT relative_file_path FROM item_media WHERE item_id = ?")
            .bind(item_id)
            .fetch_all(connection)
            .await
            .map_err(|error| AppError::database("list file paths for item deletion", error))
    }

    pub(crate) async fn delete_item_media_on(
        connection: &mut SqliteConnection,
        item_id: &str,
        media_id: &str,
    ) -> AppResult<Option<(String, String)>> {
        sqlx::query_as(
            "DELETE FROM item_media WHERE id = ? AND item_id = ?
             RETURNING relative_file_path, media_kind",
        )
        .bind(media_id)
        .bind(item_id)
        .fetch_optional(connection)
        .await
        .map_err(|error| AppError::database("delete owned item media", error))
    }

    pub(crate) async fn delete_item_on(
        connection: &mut SqliteConnection,
        item_id: &str,
    ) -> AppResult<bool> {
        let deleted = sqlx::query("DELETE FROM items WHERE id = ?")
            .bind(item_id)
            .execute(connection)
            .await
            .map_err(|error| AppError::database("delete item", error))?;
        Ok(deleted.rows_affected() == 1)
    }

    pub async fn move_item(
        &self,
        movement_id: &str,
        item_id: &str,
        input: &MoveItemInput,
    ) -> AppResult<MoveItemResult> {
        let mut connection = self.connect().await?;
        let mut transaction = Self::begin_wardrobe_write(&mut connection).await?;
        let movement = Self::move_item_on(&mut transaction, movement_id, item_id, input).await?;
        Self::commit_wardrobe_transaction(transaction).await?;
        Ok(movement)
    }

    pub(crate) async fn move_item_on(
        connection: &mut SqliteConnection,
        movement_id: &str,
        item_id: &str,
        input: &MoveItemInput,
    ) -> AppResult<MoveItemResult> {
        let current_item = Self::get_item_on(connection, item_id)
            .await?
            .ok_or(ITEM_MISSING)?;
        let updated_item_row = sqlx::query(static_sql(&[
            "UPDATE items
             SET current_location_id = ?, updated_at = CURRENT_TIMESTAMP
             WHERE id = ?
             RETURNING ",
            ITEM_SELECT_COLUMNS,
        ]))
        .bind(&input.to_location_id)
        .bind(item_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| location_constraint_error("update item location", error))?
        .ok_or(ITEM_MISSING)?;

        let movement_row = sqlx::query(
            "INSERT INTO movements (id, item_id, from_location_id, to_location_id, reason, notes)
             VALUES (?, ?, ?, ?, ?, ?)
             RETURNING id, item_id, from_location_id, to_location_id, reason, notes, moved_at",
        )
        .bind(movement_id)
        .bind(item_id)
        .bind(&current_item.current_location_id)
        .bind(&input.to_location_id)
        .bind(&input.reason)
        .bind(&input.notes)
        .fetch_one(&mut *connection)
        .await
        .map_err(|error| AppError::database("insert movement", error))?;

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
        Self::create_location_on(&mut self.connect().await?, id, input).await
    }

    pub(crate) async fn create_location_on(
        connection: &mut SqliteConnection,
        id: &str,
        input: &NewLocation,
    ) -> AppResult<Location> {
        let row = sqlx::query(
            "INSERT INTO locations (id, name, location_type, parent_id, notes)
             VALUES (?, ?, ?, ?, ?)
             RETURNING id, name, location_type, parent_id, notes, created_at, updated_at",
        )
        .bind(id)
        .bind(&input.name)
        .bind(&input.location_type)
        .bind(&input.parent_id)
        .bind(&input.notes)
        .fetch_one(connection)
        .await
        .map_err(|error| location_constraint_error("insert location", error))?;
        map_location_row(row)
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
        Self::get_location_on(&mut self.connect().await?, id).await
    }

    pub(crate) async fn get_location_on(
        connection: &mut SqliteConnection,
        id: &str,
    ) -> AppResult<Option<Location>> {
        let row = sqlx::query(
            "SELECT id, name, location_type, parent_id, notes, created_at, updated_at
             FROM locations
             WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(connection)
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
        Self::get_trip_on(&mut self.connect().await?, id).await
    }

    pub(crate) async fn get_trip_on(
        connection: &mut SqliteConnection,
        id: &str,
    ) -> AppResult<Option<Trip>> {
        let row = sqlx::query(
            "SELECT
                id, name, destination, start_date, end_date, trip_type, luggage_type, notes,
                created_at, updated_at
             FROM trips
             WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(connection)
        .await
        .map_err(|error| AppError::database("get trip", error))?;

        row.map(map_trip_row).transpose()
    }

    pub async fn update_trip(&self, trip_id: &str, input: &UpdateTripInput) -> AppResult<Trip> {
        Self::update_trip_on(&mut self.connect().await?, trip_id, input)
            .await?
            .ok_or_else(|| AppError::database("load trip after update", sqlx::Error::RowNotFound))
    }

    pub(crate) async fn update_trip_on(
        connection: &mut SqliteConnection,
        trip_id: &str,
        input: &UpdateTripInput,
    ) -> AppResult<Option<Trip>> {
        let row = sqlx::query(
            "UPDATE trips
             SET name = ?, destination = ?, start_date = ?, end_date = ?, trip_type = ?,
                 luggage_type = ?, notes = ?, updated_at = CURRENT_TIMESTAMP
             WHERE id = ?
             RETURNING id, name, destination, start_date, end_date, trip_type, luggage_type, notes, created_at, updated_at",
        )
        .bind(&input.name)
        .bind(&input.destination)
        .bind(&input.start_date)
        .bind(&input.end_date)
        .bind(&input.trip_type)
        .bind(&input.luggage_type)
        .bind(&input.notes)
        .bind(trip_id)
        .fetch_optional(connection)
        .await
        .map_err(|error| AppError::database("update trip", error))?;
        row.map(map_trip_row).transpose()
    }

    pub async fn add_trip_item(
        &self,
        trip_item_id: &str,
        trip_id: &str,
        input: &NewTripItem,
    ) -> AppResult<TripItem> {
        Self::add_trip_item_on(&mut self.connect().await?, trip_item_id, trip_id, input).await
    }

    pub(crate) async fn add_trip_item_on(
        connection: &mut SqliteConnection,
        trip_item_id: &str,
        trip_id: &str,
        input: &NewTripItem,
    ) -> AppResult<TripItem> {
        let insertion = sqlx::query(
            "INSERT INTO trip_items (id, trip_id, item_id, planned_day, status, notes)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(trip_item_id)
        .bind(trip_id)
        .bind(&input.item_id)
        .bind(&input.planned_day)
        .bind(&input.status)
        .bind(&input.notes)
        .execute(&mut *connection)
        .await;
        if let Err(error) = insertion {
            if matches!(&error, sqlx::Error::Database(error) if error.is_foreign_key_violation()) {
                if Self::get_trip_on(connection, trip_id).await?.is_none() {
                    return Err(TRIP_MISSING);
                }
                if !Self::item_exists_on(connection, &input.item_id).await? {
                    return Err(ITEM_MISSING);
                }
            }
            return Err(AppError::database("insert trip item", error));
        }

        Self::get_trip_item_on(connection, trip_id, trip_item_id)
            .await?
            .ok_or_else(|| {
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
        Self::update_trip_item_on(&mut self.connect().await?, trip_id, trip_item_id, input)
            .await?
            .ok_or_else(|| {
                AppError::database("load trip item after update", sqlx::Error::RowNotFound)
            })
    }

    pub(crate) async fn update_trip_item_on(
        connection: &mut SqliteConnection,
        trip_id: &str,
        trip_item_id: &str,
        input: &UpdateTripItemInput,
    ) -> AppResult<Option<TripItem>> {
        let row = sqlx::query(
            "UPDATE trip_items
             SET planned_day = ?, status = ?, notes = ?
             WHERE id = ? AND trip_id = ?
                 AND EXISTS (SELECT 1 FROM trips WHERE trips.id = trip_items.trip_id)
             RETURNING id, trip_id, item_id, (SELECT name FROM items WHERE items.id = trip_items.item_id) AS item_name, planned_day, status, notes",
        )
        .bind(&input.planned_day)
        .bind(&input.status)
        .bind(&input.notes)
        .bind(trip_item_id)
        .bind(trip_id)
        .fetch_optional(connection)
        .await
        .map_err(|error| AppError::database("update trip item", error))?;
        row.map(map_trip_item_row).transpose()
    }

    pub async fn delete_trip_item(&self, trip_id: &str, trip_item_id: &str) -> AppResult<bool> {
        Self::delete_trip_item_on(&mut self.connect().await?, trip_id, trip_item_id).await
    }

    pub(crate) async fn delete_trip_item_on(
        connection: &mut SqliteConnection,
        trip_id: &str,
        trip_item_id: &str,
    ) -> AppResult<bool> {
        let deleted = sqlx::query(
            "DELETE FROM trip_items WHERE id = ? AND trip_id = ?
                 AND EXISTS (SELECT 1 FROM trips WHERE trips.id = trip_items.trip_id)",
        )
        .bind(trip_item_id)
        .bind(trip_id)
        .execute(connection)
        .await
        .map_err(|error| AppError::database("delete trip item", error))?;
        Ok(deleted.rows_affected() == 1)
    }

    pub async fn create_physical_tag(
        &self,
        tag_id: &str,
        input: &NewPhysicalTag,
    ) -> AppResult<PhysicalTag> {
        Self::create_physical_tag_on(&mut self.connect().await?, tag_id, input).await
    }

    pub(crate) async fn create_physical_tag_on(
        connection: &mut SqliteConnection,
        tag_id: &str,
        input: &NewPhysicalTag,
    ) -> AppResult<PhysicalTag> {
        let row = sqlx::query(
            "INSERT INTO physical_tags (
                id, tag_type, external_identifier, label, bound_entity_type, bound_entity_id, notes
             ) VALUES (?, ?, ?, ?, ?, ?, ?)
             RETURNING id, tag_type, external_identifier, label, bound_entity_type, bound_entity_id, notes, created_at, updated_at",
        )
        .bind(tag_id)
        .bind(&input.tag_type)
        .bind(&input.external_identifier)
        .bind(&input.label)
        .bind(&input.bound_entity_type)
        .bind(&input.bound_entity_id)
        .bind(&input.notes)
        .fetch_one(connection)
        .await
        .map_err(|error| tag_constraint_error("insert physical tag", error))?;
        map_physical_tag_row(row)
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
        Self::get_physical_tag_on(&mut self.connect().await?, id).await
    }

    pub(crate) async fn get_physical_tag_on(
        connection: &mut SqliteConnection,
        id: &str,
    ) -> AppResult<Option<PhysicalTag>> {
        let row = sqlx::query(
            "SELECT
                id, tag_type, external_identifier, label, bound_entity_type, bound_entity_id,
                notes, created_at, updated_at
             FROM physical_tags
             WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(connection)
        .await
        .map_err(|error| AppError::database("get physical tag", error))?;

        row.map(map_physical_tag_row).transpose()
    }

    pub async fn update_physical_tag(
        &self,
        tag_id: &str,
        input: &crate::domain::UpdatePhysicalTagInput,
    ) -> AppResult<PhysicalTag> {
        Self::update_physical_tag_on(&mut self.connect().await?, tag_id, input)
            .await?
            .ok_or_else(|| {
                AppError::database("load physical tag after update", sqlx::Error::RowNotFound)
            })
    }

    pub(crate) async fn update_physical_tag_on(
        connection: &mut SqliteConnection,
        tag_id: &str,
        input: &crate::domain::UpdatePhysicalTagInput,
    ) -> AppResult<Option<PhysicalTag>> {
        let row = sqlx::query(
            "UPDATE physical_tags
             SET tag_type = ?, external_identifier = ?, label = ?, bound_entity_type = ?,
                 bound_entity_id = ?, notes = ?, updated_at = CURRENT_TIMESTAMP
             WHERE id = ?
             RETURNING id, tag_type, external_identifier, label, bound_entity_type, bound_entity_id, notes, created_at, updated_at",
        )
        .bind(&input.tag_type)
        .bind(&input.external_identifier)
        .bind(&input.label)
        .bind(&input.bound_entity_type)
        .bind(&input.bound_entity_id)
        .bind(&input.notes)
        .bind(tag_id)
        .fetch_optional(connection)
        .await
        .map_err(|error| tag_constraint_error("update physical tag", error))?;
        row.map(map_physical_tag_row).transpose()
    }

    pub async fn delete_physical_tag(&self, tag_id: &str) -> AppResult<bool> {
        let mut connection = self.connect().await?;
        let result = sqlx::query("DELETE FROM physical_tags WHERE id = ?")
            .bind(tag_id)
            .execute(&mut connection)
            .await
            .map_err(|error| AppError::database("delete physical tag", error))?;

        Ok(result.rows_affected() == 1)
    }

    pub(crate) async fn delete_physical_tags_for_bound_entity_on(
        connection: &mut SqliteConnection,
        entity_type: &str,
        entity_id: &str,
    ) -> AppResult<u64> {
        let result = sqlx::query(
            "DELETE FROM physical_tags WHERE bound_entity_type = ? AND bound_entity_id = ?",
        )
        .bind(entity_type)
        .bind(entity_id)
        .execute(connection)
        .await
        .map_err(|error| AppError::database("delete physical tags for bound entity", error))?;

        Ok(result.rows_affected())
    }

    pub async fn resolve_physical_tag(
        &self,
        input: &ResolvePhysicalTagInput,
    ) -> AppResult<Option<ResolvedPhysicalTag>> {
        Self::resolve_physical_tag_on(&mut self.connect().await?, input).await
    }

    pub(crate) async fn resolve_physical_tag_on(
        connection: &mut SqliteConnection,
        input: &ResolvePhysicalTagInput,
    ) -> AppResult<Option<ResolvedPhysicalTag>> {
        let row = sqlx::query(
            "SELECT tag.id, tag.tag_type, tag.external_identifier, tag.label, tag.bound_entity_type,
                    tag.bound_entity_id, tag.notes, tag.created_at, tag.updated_at,
                    coalesce(items.name, locations.name) AS entity_name
             FROM physical_tags AS tag
             LEFT JOIN items ON tag.bound_entity_type = 'item' AND items.id = tag.bound_entity_id
             LEFT JOIN locations ON tag.bound_entity_type = 'location' AND locations.id = tag.bound_entity_id
             WHERE tag.tag_type = ? AND tag.external_identifier = ?",
        )
        .bind(&input.tag_type)
        .bind(&input.external_identifier)
        .fetch_optional(connection)
        .await
        .map_err(|error| AppError::database("resolve physical tag", error))?;
        row.map(|row| {
            let entity_name = row
                .try_get("entity_name")
                .map_err(|error| AppError::database("read tag entity name", error))?;
            Ok(ResolvedPhysicalTag {
                tag: map_physical_tag_row(row)?,
                entity_name,
            })
        })
        .transpose()
    }

    pub async fn create_pairing_approval(
        &self,
        approval_id: &str,
        pairing_code_sha256: &[u8],
        requested_device_name: Option<&str>,
    ) -> AppResult<PairingApproval> {
        let mut connection = self.connect().await?;
        sqlx::query(
            "INSERT INTO pairing_approvals (
                id, pairing_code, requested_device_name, status, expires_at
             ) VALUES (?, ?, ?, 'pending', datetime('now', '+10 minutes'))",
        )
        .bind(approval_id)
        .bind(pairing_code_sha256)
        .bind(requested_device_name)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("insert pairing approval", error))?;

        self.get_pairing_approval(approval_id)
            .await?
            .ok_or_else(|| {
                AppError::database(
                    "load pairing approval after insert",
                    sqlx::Error::RowNotFound,
                )
            })
    }

    pub async fn get_pairing_approval(
        &self,
        approval_id: &str,
    ) -> AppResult<Option<PairingApproval>> {
        let mut connection = self.connect().await?;
        let row = sqlx::query(
            "SELECT id, '' AS pairing_code, requested_device_name, status, expires_at, consumed_at, created_at
             FROM pairing_approvals
             WHERE id = ?",
        )
        .bind(approval_id)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("get pairing approval", error))?;

        row.map(map_pairing_approval_row).transpose()
    }

    pub async fn list_pairing_approvals(&self) -> AppResult<Vec<PairingApproval>> {
        let mut connection = self.connect().await?;
        let rows = sqlx::query(
            "SELECT id, '' AS pairing_code, requested_device_name, status, expires_at, consumed_at, created_at
             FROM pairing_approvals
             ORDER BY created_at DESC, id DESC",
        )
        .fetch_all(&mut connection)
        .await
        .map_err(|error| AppError::database("list pairing approvals", error))?;

        rows.into_iter()
            .map(map_pairing_approval_row)
            .collect::<AppResult<Vec<_>>>()
    }

    pub async fn consume_pairing_approval_and_create_device(
        &self,
        pairing_code_sha256: &[u8],
        device_id: &str,
        display_name: &str,
        certificate_pem: &str,
        certificate_fingerprint_sha256: &str,
    ) -> AppResult<Option<(PairingApproval, TrustedDevice)>> {
        let mut connection = self.connect().await?;
        let mut transaction = connection
            .begin()
            .await
            .map_err(|error| AppError::database("begin atomic device enrollment", error))?;
        let approval_row = sqlx::query(
            "UPDATE pairing_approvals
             SET status = 'consumed', consumed_at = CURRENT_TIMESTAMP
             WHERE pairing_code = ? AND status = 'pending'
                   AND expires_at > CURRENT_TIMESTAMP
             RETURNING id, '' AS pairing_code, requested_device_name, status,
                       expires_at, consumed_at, created_at",
        )
        .bind(pairing_code_sha256)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| AppError::database("consume single-use pairing approval", error))?;

        let Some(approval_row) = approval_row else {
            transaction.rollback().await.map_err(|error| {
                AppError::database("roll back invalid device enrollment", error)
            })?;
            return Ok(None);
        };
        let approval = map_pairing_approval_row(approval_row)?;

        sqlx::query(
            "INSERT INTO trusted_devices (
                id, display_name, certificate_pem, certificate_fingerprint_sha256, status
             ) VALUES (?, ?, ?, ?, 'active')",
        )
        .bind(device_id)
        .bind(display_name)
        .bind(certificate_pem)
        .bind(certificate_fingerprint_sha256)
        .execute(&mut *transaction)
        .await
        .map_err(|error| AppError::database("insert trusted device during enrollment", error))?;

        let device_row = sqlx::query(
            "SELECT id, display_name, certificate_pem, certificate_fingerprint_sha256,
                    status, paired_at, last_seen_at, revoked_at, notes
             FROM trusted_devices WHERE id = ?",
        )
        .bind(device_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| AppError::database("read trusted device after enrollment", error))?;
        let device = map_trusted_device_row(device_row)?;

        transaction
            .commit()
            .await
            .map_err(|error| AppError::database("commit atomic device enrollment", error))?;
        Ok(Some((approval, device)))
    }

    pub async fn is_pairing_approval_pending(&self, pairing_code_sha256: &[u8]) -> AppResult<bool> {
        let mut connection = self.connect().await?;
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM pairing_approvals
             WHERE pairing_code = ? AND status = 'pending' AND expires_at > CURRENT_TIMESTAMP)",
        )
        .bind(pairing_code_sha256)
        .fetch_one(&mut connection)
        .await
        .map_err(|error| AppError::database("check pending pairing approval", error))
    }

    pub async fn create_trusted_device(
        &self,
        device_id: &str,
        display_name: &str,
        certificate_pem: &str,
        certificate_fingerprint_sha256: &str,
    ) -> AppResult<TrustedDevice> {
        let mut connection = self.connect().await?;
        sqlx::query(
            "INSERT INTO trusted_devices (
                id, display_name, certificate_pem, certificate_fingerprint_sha256, status
             ) VALUES (?, ?, ?, ?, 'active')",
        )
        .bind(device_id)
        .bind(display_name)
        .bind(certificate_pem)
        .bind(certificate_fingerprint_sha256)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("insert trusted device", error))?;

        self.get_trusted_device(device_id).await?.ok_or_else(|| {
            AppError::database("load trusted device after insert", sqlx::Error::RowNotFound)
        })
    }

    pub async fn list_trusted_devices(&self) -> AppResult<Vec<TrustedDevice>> {
        let mut connection = self.connect().await?;
        let rows = sqlx::query(
            "SELECT id, display_name, certificate_pem, certificate_fingerprint_sha256, status,
                    paired_at, last_seen_at, revoked_at, notes
             FROM trusted_devices
             ORDER BY paired_at, id",
        )
        .fetch_all(&mut connection)
        .await
        .map_err(|error| AppError::database("list trusted devices", error))?;

        rows.into_iter()
            .map(map_trusted_device_row)
            .collect::<AppResult<Vec<_>>>()
    }

    pub async fn get_trusted_device(&self, device_id: &str) -> AppResult<Option<TrustedDevice>> {
        let mut connection = self.connect().await?;
        let row = sqlx::query(
            "SELECT id, display_name, certificate_pem, certificate_fingerprint_sha256, status,
                    paired_at, last_seen_at, revoked_at, notes
             FROM trusted_devices
             WHERE id = ?",
        )
        .bind(device_id)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("get trusted device", error))?;

        row.map(map_trusted_device_row).transpose()
    }

    pub async fn get_trusted_device_by_fingerprint(
        &self,
        fingerprint: &str,
    ) -> AppResult<Option<TrustedDevice>> {
        let mut connection = self.connect().await?;
        let row = sqlx::query(
            "SELECT id, display_name, certificate_pem, certificate_fingerprint_sha256, status,
                    paired_at, last_seen_at, revoked_at, notes
             FROM trusted_devices
             WHERE certificate_fingerprint_sha256 = ?",
        )
        .bind(fingerprint)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("get trusted device by fingerprint", error))?;

        row.map(map_trusted_device_row).transpose()
    }

    pub(crate) async fn save_device_challenge(
        &self,
        device_id: &str,
        digest: &str,
        ttl_seconds: u32,
    ) -> AppResult<bool> {
        let mut connection = self.connect().await?;
        let result = sqlx::query(
            "INSERT INTO device_challenges(device_id, challenge_sha256, expires_at)
             SELECT id, ?, unixepoch() + ? FROM trusted_devices
             WHERE id = ? AND status = 'active'
             ON CONFLICT(device_id) DO UPDATE SET
                 challenge_sha256 = excluded.challenge_sha256, expires_at = excluded.expires_at",
        )
        .bind(digest)
        .bind(i64::from(ttl_seconds))
        .bind(device_id)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("issue device challenge", error))?;
        Ok(result.rows_affected() == 1)
    }

    pub(crate) async fn open_proven_session(
        &self,
        device_id: &str,
        challenge_digest: &str,
        session_id: &str,
        bearer_digest: &str,
        transport_kind: &str,
        transport_address: Option<&str>,
    ) -> AppResult<Option<DeviceSession>> {
        let mut connection = self.connect().await?;
        let mut transaction = connection
            .begin()
            .await
            .map_err(|error| AppError::database("begin proven device session", error))?;
        let consumed = sqlx::query(
            "DELETE FROM device_challenges
             WHERE device_id = ? AND challenge_sha256 = ? AND expires_at > unixepoch()
                AND EXISTS (SELECT 1 FROM trusted_devices
                            WHERE id = device_challenges.device_id AND status = 'active')",
        )
        .bind(device_id)
        .bind(challenge_digest)
        .execute(&mut *transaction)
        .await
        .map_err(|error| AppError::database("consume single-use device challenge", error))?;
        if consumed.rows_affected() != 1 {
            transaction
                .rollback()
                .await
                .map_err(|error| AppError::database("roll back unused device challenge", error))?;
            return Ok(None);
        }

        sqlx::query(static_sql(&[
            "UPDATE device_sessions
             SET status = CASE WHEN ",
            DEVICE_SESSION_UNEXPIRED,
            " THEN 'closed' ELSE 'expired' END,
                 ended_at = CURRENT_TIMESTAMP,
                 end_reason = CASE WHEN ",
            DEVICE_SESSION_UNEXPIRED,
            "
                                   THEN 'superseded-by-new-session' ELSE 'heartbeat-timeout' END
             WHERE device_id = ? AND status = 'active'",
        ]))
        .bind(device_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| AppError::database("retire previous device session", error))?;

        let row = sqlx::query(static_sql(&[
            "INSERT INTO device_sessions (
                id, device_id, session_token_sha256, status, transport_kind, transport_address,
                expires_at
             ) VALUES (?, ?, ?, 'active', ?, ?, datetime('now', '+90 seconds'))
             RETURNING ",
            DEVICE_SESSION_COLUMNS,
        ]))
        .bind(session_id)
        .bind(device_id)
        .bind(bearer_digest)
        .bind(transport_kind)
        .bind(transport_address)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| AppError::database("insert proven device session", error))?;
        let session = map_device_session_row(row)?;
        touch_device(&mut transaction, device_id).await?;
        transaction
            .commit()
            .await
            .map_err(|error| AppError::database("commit proven device session", error))?;
        Ok(Some(session))
    }

    pub async fn expire_stale_sessions(&self) -> AppResult<()> {
        let mut connection = self.connect().await?;
        sqlx::query(static_sql(&[
            "UPDATE device_sessions
             SET status = 'expired', ended_at = CURRENT_TIMESTAMP, end_reason = 'heartbeat-timeout'
             WHERE status = 'active' AND NOT (",
            DEVICE_SESSION_UNEXPIRED,
            ")",
        ]))
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("expire stale sessions", error))?;
        Ok(())
    }

    pub async fn list_device_sessions(&self) -> AppResult<Vec<DeviceSession>> {
        let mut connection = self.connect().await?;
        let rows = sqlx::query(static_sql(&[
            "SELECT ",
            DEVICE_SESSION_COLUMNS,
            "
             FROM device_sessions ORDER BY started_at DESC, id DESC",
        ]))
        .fetch_all(&mut connection)
        .await
        .map_err(|error| AppError::database("list device sessions", error))?;

        rows.into_iter()
            .map(map_device_session_row)
            .collect::<AppResult<Vec<_>>>()
    }

    pub(crate) async fn find_session_by_bearer(
        &self,
        bearer_digest: &str,
    ) -> AppResult<Option<DeviceSessionRecord>> {
        let mut connection = self.connect().await?;
        let row = sqlx::query(static_sql(&[
            "SELECT ",
            DEVICE_SESSION_COLUMNS,
            ",
                    (",
            DEVICE_SESSION_UNEXPIRED,
            ") AS unexpired,
                    (SELECT status FROM trusted_devices WHERE id = device_sessions.device_id) AS device_status
             FROM device_sessions WHERE session_token_sha256 = ?"
        ]))
        .bind(bearer_digest)
        .fetch_optional(&mut connection)
        .await
        .map_err(|error| AppError::database("get device session by bearer digest", error))?;

        row.map(|row| {
            let device_status = row
                .try_get("device_status")
                .map_err(|error| AppError::database("read session's device status", error))?;
            let unexpired = row
                .try_get("unexpired")
                .map_err(|error| AppError::database("read session expiration", error))?;
            Ok(DeviceSessionRecord {
                device_status,
                unexpired,
                session: map_device_session_row(row)?,
            })
        })
        .transpose()
    }

    pub(crate) async fn heartbeat_device_session(
        &self,
        session_id: &str,
        bearer_digest: &str,
    ) -> AppResult<Option<DeviceSession>> {
        let mut connection = self.connect().await?;
        let mut transaction = connection
            .begin()
            .await
            .map_err(|error| AppError::database("begin device heartbeat", error))?;
        let row = sqlx::query(static_sql(&[
            "UPDATE device_sessions
             SET last_heartbeat_at = CURRENT_TIMESTAMP,
                 expires_at = min(datetime('now', '+90 seconds'), datetime(started_at, '+24 hours'))
             WHERE id = ? AND session_token_sha256 = ?
                 AND ",
            DEVICE_SESSION_ACTIVE,
            " AND ",
            DEVICE_SESSION_UNEXPIRED,
            "
             RETURNING ",
            DEVICE_SESSION_COLUMNS,
        ]))
        .bind(session_id)
        .bind(bearer_digest)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| AppError::database("heartbeat authorized device session", error))?;
        let session = row.map(map_device_session_row).transpose()?;
        if let Some(session) = &session {
            touch_device(&mut transaction, &session.device_id).await?;
        }
        transaction
            .commit()
            .await
            .map_err(|error| AppError::database("commit device heartbeat", error))?;
        Ok(session)
    }

    pub(crate) async fn close_device_session(
        &self,
        session_id: &str,
        bearer_digest: &str,
        reason: &str,
    ) -> AppResult<bool> {
        let mut connection = self.connect().await?;
        let result = sqlx::query(static_sql(&[
            "UPDATE device_sessions
             SET status = 'closed', ended_at = CURRENT_TIMESTAMP, end_reason = ?
             WHERE id = ? AND session_token_sha256 = ?
                 AND ",
            DEVICE_SESSION_ACTIVE,
            " AND ",
            DEVICE_SESSION_UNEXPIRED,
        ]))
        .bind(reason)
        .bind(session_id)
        .bind(bearer_digest)
        .execute(&mut connection)
        .await
        .map_err(|error| AppError::database("close authorized device session", error))?;
        Ok(result.rows_affected() == 1)
    }

    pub(crate) async fn revoke_trusted_device(&self, device_id: &str) -> AppResult<bool> {
        let mut connection = self.connect().await?;
        let mut transaction = connection
            .begin()
            .await
            .map_err(|error| AppError::database("begin trusted device revocation", error))?;
        let device = sqlx::query(
            "UPDATE trusted_devices
             SET status = 'revoked', revoked_at = coalesce(revoked_at, CURRENT_TIMESTAMP)
             WHERE id = ?",
        )
        .bind(device_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| AppError::database("revoke trusted device", error))?;
        if device.rows_affected() == 1 {
            sqlx::query("DELETE FROM device_challenges WHERE device_id = ?")
                .bind(device_id)
                .execute(&mut *transaction)
                .await
                .map_err(|error| AppError::database("remove revoked device challenge", error))?;
            sqlx::query(
                "UPDATE device_sessions
                 SET status = 'closed', ended_at = CURRENT_TIMESTAMP, end_reason = 'device-revoked'
                 WHERE device_id = ? AND status = 'active'",
            )
            .bind(device_id)
            .execute(&mut *transaction)
            .await
            .map_err(|error| AppError::database("close revoked device sessions", error))?;
        }
        transaction
            .commit()
            .await
            .map_err(|error| AppError::database("commit trusted device revocation", error))?;
        Ok(device.rows_affected() == 1)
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

    pub(crate) async fn connect(&self) -> AppResult<SqliteConnection> {
        db::open_connection(&self.database_file).await
    }

    pub(crate) async fn begin_wardrobe_write(
        connection: &mut SqliteConnection,
    ) -> AppResult<Transaction<'_, Sqlite>> {
        connection
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|error| AppError::database("begin wardrobe update", error))
    }

    pub(crate) async fn commit_wardrobe_transaction(
        transaction: Transaction<'_, Sqlite>,
    ) -> AppResult<()> {
        transaction
            .commit()
            .await
            .map_err(|error| AppError::database("commit wardrobe update", error))
    }

    pub(crate) async fn begin_wardrobe_read(
        connection: &mut SqliteConnection,
    ) -> AppResult<Transaction<'_, Sqlite>> {
        connection
            .begin()
            .await
            .map_err(|error| AppError::database("begin wardrobe lookup", error))
    }

    pub(crate) async fn reference_presence_on(
        connection: &mut SqliteConnection,
        id: &str,
    ) -> AppResult<(bool, bool, bool, bool)> {
        sqlx::query_as(
            "SELECT EXISTS(SELECT 1 FROM items WHERE id = ?),
                    EXISTS(SELECT 1 FROM locations WHERE id = ?),
                    EXISTS(SELECT 1 FROM trips WHERE id = ?),
                    EXISTS(SELECT 1 FROM physical_tags WHERE id = ?)
                      OR EXISTS(SELECT 1 FROM trip_items WHERE id = ?)",
        )
        .bind(id)
        .bind(id)
        .bind(id)
        .bind(id)
        .bind(id)
        .fetch_one(connection)
        .await
        .map_err(|error| AppError::database("validate referenced wardrobe record", error))
    }

    pub(crate) async fn get_trip_item_on(
        connection: &mut SqliteConnection,
        trip_id: &str,
        trip_item_id: &str,
    ) -> AppResult<Option<TripItem>> {
        let row = sqlx::query(
            "SELECT
                trip_items.id, trip_items.trip_id, trip_items.item_id, items.name AS item_name,
                trip_items.planned_day, trip_items.status, trip_items.notes
             FROM trip_items
             INNER JOIN items ON items.id = trip_items.item_id
             INNER JOIN trips ON trips.id = trip_items.trip_id
             WHERE trip_items.id = ? AND trip_items.trip_id = ?",
        )
        .bind(trip_item_id)
        .bind(trip_id)
        .fetch_optional(connection)
        .await
        .map_err(|error| AppError::database("get trip item", error))?;

        row.map(map_trip_item_row).transpose()
    }
}

fn location_constraint_error(context: &'static str, error: sqlx::Error) -> AppError {
    match &error {
        sqlx::Error::Database(error) if error.is_foreign_key_violation() => LOCATION_MISSING,
        _ => AppError::database(context, error),
    }
}

fn tag_constraint_error(context: &'static str, error: sqlx::Error) -> AppError {
    match &error {
        sqlx::Error::Database(error) if error.is_unique_violation() => AppError::Conflict {
            message: "A tag with this type and identifier already exists.",
        },
        _ => AppError::database(context, error),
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

fn map_pairing_approval_row(row: sqlx::sqlite::SqliteRow) -> AppResult<PairingApproval> {
    Ok(PairingApproval {
        id: row
            .try_get("id")
            .map_err(|error| AppError::database("read pairing_approval.id", error))?,
        pairing_code: row
            .try_get("pairing_code")
            .map_err(|error| AppError::database("read pairing_approval.pairing_code", error))?,
        requested_device_name: row.try_get("requested_device_name").map_err(|error| {
            AppError::database("read pairing_approval.requested_device_name", error)
        })?,
        status: row
            .try_get("status")
            .map_err(|error| AppError::database("read pairing_approval.status", error))?,
        expires_at: row
            .try_get("expires_at")
            .map_err(|error| AppError::database("read pairing_approval.expires_at", error))?,
        consumed_at: row
            .try_get("consumed_at")
            .map_err(|error| AppError::database("read pairing_approval.consumed_at", error))?,
        created_at: row
            .try_get("created_at")
            .map_err(|error| AppError::database("read pairing_approval.created_at", error))?,
    })
}

fn map_trusted_device_row(row: sqlx::sqlite::SqliteRow) -> AppResult<TrustedDevice> {
    Ok(TrustedDevice {
        id: row
            .try_get("id")
            .map_err(|error| AppError::database("read trusted_device.id", error))?,
        display_name: row
            .try_get("display_name")
            .map_err(|error| AppError::database("read trusted_device.display_name", error))?,
        certificate_pem: row
            .try_get("certificate_pem")
            .map_err(|error| AppError::database("read trusted_device.certificate_pem", error))?,
        certificate_fingerprint_sha256: row.try_get("certificate_fingerprint_sha256").map_err(
            |error| AppError::database("read trusted_device.certificate_fingerprint_sha256", error),
        )?,
        status: row
            .try_get("status")
            .map_err(|error| AppError::database("read trusted_device.status", error))?,
        paired_at: row
            .try_get("paired_at")
            .map_err(|error| AppError::database("read trusted_device.paired_at", error))?,
        last_seen_at: row
            .try_get("last_seen_at")
            .map_err(|error| AppError::database("read trusted_device.last_seen_at", error))?,
        revoked_at: row
            .try_get("revoked_at")
            .map_err(|error| AppError::database("read trusted_device.revoked_at", error))?,
        notes: row
            .try_get("notes")
            .map_err(|error| AppError::database("read trusted_device.notes", error))?,
    })
}

async fn touch_device(connection: &mut SqliteConnection, device_id: &str) -> AppResult<()> {
    sqlx::query("UPDATE trusted_devices SET last_seen_at = CURRENT_TIMESTAMP WHERE id = ?")
        .bind(device_id)
        .execute(connection)
        .await
        .map_err(|error| AppError::database("update trusted device last seen", error))?;
    Ok(())
}

fn map_device_session_row(row: sqlx::sqlite::SqliteRow) -> AppResult<DeviceSession> {
    Ok(DeviceSession {
        id: row
            .try_get("id")
            .map_err(|error| AppError::database("read device_session.id", error))?,
        device_id: row
            .try_get("device_id")
            .map_err(|error| AppError::database("read device_session.device_id", error))?,
        status: row
            .try_get("status")
            .map_err(|error| AppError::database("read device_session.status", error))?,
        transport_kind: row
            .try_get("transport_kind")
            .map_err(|error| AppError::database("read device_session.transport_kind", error))?,
        transport_address: row
            .try_get("transport_address")
            .map_err(|error| AppError::database("read device_session.transport_address", error))?,
        started_at: row
            .try_get("started_at")
            .map_err(|error| AppError::database("read device_session.started_at", error))?,
        last_heartbeat_at: row
            .try_get("last_heartbeat_at")
            .map_err(|error| AppError::database("read device_session.last_heartbeat_at", error))?,
        expires_at: row
            .try_get("expires_at")
            .map_err(|error| AppError::database("read device_session.expires_at", error))?,
        ended_at: row
            .try_get("ended_at")
            .map_err(|error| AppError::database("read device_session.ended_at", error))?,
        end_reason: row
            .try_get("end_reason")
            .map_err(|error| AppError::database("read device_session.end_reason", error))?,
    })
}

// Only SQL fragments fixed in the program can enter this statement. Request values use bind().
fn static_sql(parts: &[&'static str]) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(parts.concat())
}

fn push_where(query_builder: &mut QueryBuilder<sqlx::Sqlite>, has_clause: &mut bool) {
    if *has_clause {
        query_builder.push(" AND ");
    } else {
        query_builder.push(" WHERE ");
        *has_clause = true;
    }
}

fn push_optional_eq(
    query_builder: &mut QueryBuilder<sqlx::Sqlite>,
    has_clause: &mut bool,
    column: &'static str,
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
    query_builder: &mut QueryBuilder<sqlx::Sqlite>,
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

fn changed_string_list(values: &[String], previous: Option<&[String]>) -> Option<String> {
    (previous != Some(values)).then(|| serialize_string_list(values))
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

async fn count_rows(connection: &mut SqliteConnection, table_name: &'static str) -> AppResult<i64> {
    let mut query = QueryBuilder::<Sqlite>::new("SELECT COUNT(*) AS count FROM ");
    query.push(table_name);
    query
        .build_query_scalar::<i64>()
        .fetch_one(connection)
        .await
        .map_err(|error| AppError::database(format!("count rows in {table_name}"), error))
}
