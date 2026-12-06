use std::collections::HashSet;

use sqlx::SqliteConnection;

use crate::error::{AppError, AppResult};
use crate::infra::{LogLevel, log_operation};
use crate::repositories::{MediaPublication, SqliteWardrobeRepository as Repository};

use super::WardrobeService;

impl WardrobeService {
    pub(crate) async fn recover_media(&self) -> AppResult<()> {
        let Some(_guard) = self.media_storage.try_media_recovery()? else {
            // Another process is still serving a staged upload or collecting a deletion.
            return Ok(());
        };

        let publications = self.repository.list_media_publications().await?;
        let mut retained_stages = HashSet::new();
        for intent in publications {
            if self.recover_media_publication(&intent).await.is_err() {
                retained_stages.insert(intent.stage_path);
                pending_recovery("publication");
            }
        }
        if self
            .media_storage
            .remove_abandoned_stages(&retained_stages)
            .is_err()
        {
            pending_recovery("staging");
        }

        self.collect_media_deletions_locked().await
    }

    pub(crate) async fn collect_media_deletions(&self) -> AppResult<()> {
        let _guard = self.media_storage.media_write_guard().await?;
        self.collect_media_deletions_locked().await
    }

    async fn recover_media_publication(&self, intent: &MediaPublication) -> AppResult<()> {
        let mut connection = self.repository.connect().await?;
        let mut transaction = Repository::begin_media_attachment(&mut connection).await?;
        let identity = self
            .media_storage
            .queued_media_identity(&intent.item_id, &intent.final_path)?;
        let has_reference = self
            .has_remaining_media_reference(
                &mut transaction,
                &intent.final_path,
                identity.as_deref(),
            )
            .await?;
        self.media_storage.reconcile_publication(
            &intent.item_id,
            &intent.stage_path,
            &intent.final_path,
            has_reference,
        )?;
        if !Repository::delete_media_publication_on(&mut transaction, intent).await? {
            return Err(AppError::config(
                "media publication intent changed during recovery",
            ));
        }
        Repository::commit_media_attachment(transaction).await
    }

    async fn collect_media_deletions_locked(&self) -> AppResult<()> {
        let pending = self.repository.list_media_deletions().await?;
        for entry in pending {
            if self
                .collect_media_deletion(&entry.relative_path)
                .await
                .is_err()
            {
                pending_recovery("deletion");
            }
        }
        Ok(())
    }

    async fn collect_media_deletion(&self, relative_path: &str) -> AppResult<()> {
        let mut connection = self.repository.connect().await?;
        let mut transaction = Repository::begin_media_attachment(&mut connection).await?;
        let Some(entry) =
            Repository::get_media_deletion_on(&mut transaction, relative_path).await?
        else {
            return Ok(());
        };
        if self
            .has_remaining_media_reference(
                &mut transaction,
                &entry.relative_path,
                entry.file_identity.as_deref(),
            )
            .await?
        {
            // A later deletion of the last alias will make this same queue entry collectible.
            return Ok(());
        }
        self.media_storage.remove_queued_media(
            &entry.item_id,
            &entry.relative_path,
            entry.file_identity.as_deref(),
        )?;
        if !Repository::delete_media_deletion_on(&mut transaction, &entry).await? {
            return Err(AppError::config(
                "pending media removal changed during recovery",
            ));
        }
        Repository::commit_media_attachment(transaction).await
    }

    async fn has_remaining_media_reference(
        &self,
        connection: &mut SqliteConnection,
        relative_path: &str,
        expected_identity: Option<&str>,
    ) -> AppResult<bool> {
        if Repository::has_media_reference_on(connection, relative_path).await? {
            return Ok(true);
        }
        let Some(expected_identity) = expected_identity else {
            // An unproven deletion may only clear an already absent path.
            return Ok(false);
        };
        for candidate in Repository::remaining_media_paths_on(connection).await? {
            if self.media_storage.media_reference_may_alias(
                relative_path,
                &candidate,
                Some(expected_identity),
            )? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn pending_recovery(operation: &'static str) {
    log_operation(
        LogLevel::Warn,
        "media.recovery",
        "Media recovery work remains queued",
        serde_json::json!({ "operation": operation }),
    );
}
