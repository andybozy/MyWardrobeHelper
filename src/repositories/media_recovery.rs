use sqlx::{FromRow, SqliteConnection};

use crate::error::{AppError, AppResult, ITEM_MISSING};

use super::SqliteWardrobeRepository;

#[derive(Debug, FromRow)]
pub(crate) struct MediaPublication {
    pub(crate) media_id: String,
    pub(crate) item_id: String,
    pub(crate) final_path: String,
    pub(crate) stage_path: String,
}

#[derive(Debug, FromRow)]
pub(crate) struct MediaDeletion {
    pub(crate) relative_path: String,
    pub(crate) item_id: String,
    pub(crate) file_identity: Option<String>,
}

impl SqliteWardrobeRepository {
    pub(crate) async fn register_media_publications(
        &self,
        intents: &[MediaPublication],
    ) -> AppResult<()> {
        let mut connection = self.connect().await?;
        let mut transaction = Self::begin_media_attachment(&mut connection).await?;
        if let Some(first) = intents.first()
            && !Self::item_exists_on(&mut transaction, &first.item_id).await?
        {
            return Err(ITEM_MISSING);
        }
        for intent in intents {
            sqlx::query(
                "INSERT INTO media_publications (media_id, item_id, final_path, stage_path)
                 VALUES (?, ?, ?, ?)",
            )
            .bind(&intent.media_id)
            .bind(&intent.item_id)
            .bind(&intent.final_path)
            .bind(&intent.stage_path)
            .execute(&mut *transaction)
            .await
            .map_err(|error| AppError::database("record a media publication intent", error))?;
        }
        Self::commit_media_attachment(transaction).await
    }

    pub(crate) async fn list_media_publications(&self) -> AppResult<Vec<MediaPublication>> {
        let mut connection = self.connect().await?;
        sqlx::query_as(
            "SELECT media_id, item_id, final_path, stage_path
             FROM media_publications ORDER BY media_id",
        )
        .fetch_all(&mut connection)
        .await
        .map_err(|error| AppError::database("list media publication intents", error))
    }

    pub(crate) async fn delete_media_publication_on(
        connection: &mut SqliteConnection,
        intent: &MediaPublication,
    ) -> AppResult<bool> {
        let changes = sqlx::query(
            "DELETE FROM media_publications
             WHERE media_id = ? AND item_id = ? AND final_path = ? AND stage_path = ?",
        )
        .bind(&intent.media_id)
        .bind(&intent.item_id)
        .bind(&intent.final_path)
        .bind(&intent.stage_path)
        .execute(connection)
        .await
        .map_err(|error| AppError::database("clear a media publication intent", error))?;
        Ok(changes.rows_affected() == 1)
    }

    pub(crate) async fn enqueue_media_deletion_on(
        connection: &mut SqliteConnection,
        relative_path: &str,
        item_id: &str,
        file_identity: Option<&str>,
    ) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO media_deletions (relative_path, item_id, file_identity) VALUES (?, ?, ?)
             ON CONFLICT(relative_path) DO NOTHING",
        )
        .bind(relative_path)
        .bind(item_id)
        .bind(file_identity)
        .execute(connection)
        .await
        .map_err(|error| AppError::database("queue media for removal", error))?;
        Ok(())
    }

    pub(crate) async fn list_media_deletions(&self) -> AppResult<Vec<MediaDeletion>> {
        let mut connection = self.connect().await?;
        Self::list_media_deletions_on(&mut connection).await
    }

    pub(crate) async fn list_media_deletions_on(
        connection: &mut SqliteConnection,
    ) -> AppResult<Vec<MediaDeletion>> {
        sqlx::query_as(
            "SELECT relative_path, item_id, file_identity FROM media_deletions ORDER BY relative_path",
        )
        .fetch_all(connection)
        .await
        .map_err(|error| AppError::database("list pending media removals", error))
    }

    pub(crate) async fn get_media_deletion_on(
        connection: &mut SqliteConnection,
        relative_path: &str,
    ) -> AppResult<Option<MediaDeletion>> {
        sqlx::query_as("SELECT relative_path, item_id, file_identity FROM media_deletions WHERE relative_path = ?")
            .bind(relative_path)
            .fetch_optional(connection)
            .await
            .map_err(|error| AppError::database("read a pending media removal", error))
    }

    pub(crate) async fn delete_media_deletion_on(
        connection: &mut SqliteConnection,
        deletion: &MediaDeletion,
    ) -> AppResult<bool> {
        let changes =
            sqlx::query("DELETE FROM media_deletions WHERE relative_path = ? AND item_id = ?")
                .bind(&deletion.relative_path)
                .bind(&deletion.item_id)
                .execute(connection)
                .await
                .map_err(|error| AppError::database("clear a pending media removal", error))?;
        Ok(changes.rows_affected() == 1)
    }

    pub(crate) async fn has_media_reference_on(
        connection: &mut SqliteConnection,
        relative_path: &str,
    ) -> AppResult<bool> {
        // Preserve historical aliases on case-insensitive filesystems. Conservatively retaining
        // a case-only variant on a case-sensitive filesystem is safer than losing a shared file.
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM item_media WHERE relative_file_path = ? COLLATE NOCASE)",
        )
        .bind(relative_path)
        .fetch_one(connection)
        .await
        .map_err(|error| AppError::database("check remaining media references", error))
    }

    pub(crate) async fn remaining_media_paths_on(
        connection: &mut SqliteConnection,
    ) -> AppResult<Vec<String>> {
        sqlx::query_scalar(
            "SELECT DISTINCT relative_file_path FROM item_media
             WHERE relative_file_path LIKE 'media/items/%'",
        )
        .fetch_all(connection)
        .await
        .map_err(|error| AppError::database("check remaining media path aliases", error))
    }
}
