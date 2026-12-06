#![cfg(unix)]

#[path = "support/mcp.rs"]
mod mcp;
mod support;

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use axum::body::{Body, to_bytes};
use axum::http::{StatusCode, header};
use mcp::Mcp;
use mywardrobehelper::app::{AppContext, open_context};
use mywardrobehelper::config::AppConfig;
use mywardrobehelper::db;
use mywardrobehelper::domain::{NewItemMediaInput, NewPhysicalTag};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use support::{Rest, Sandbox};
use tower::ServiceExt;

const GARMENT: &str = "item-recovery-fixture";
const OTHER: &str = "item-recovery-unrelated";
const PNG: &[u8] = include_bytes!("fixtures/media/swatch.png");
const JPG: &[u8] = include_bytes!("fixtures/media/swatch.jpg");

struct Recovery {
    config: AppConfig,
    database: PathBuf,
    _sandbox: Sandbox,
}

impl Recovery {
    async fn new() -> Self {
        let sandbox = Sandbox::new();
        let initial = sandbox.context().await;
        let fixture = Self {
            config: initial.config,
            database: initial.layout.database_file,
            _sandbox: sandbox,
        };
        let mut connection = fixture.connect().await;
        for id in [GARMENT, OTHER] {
            sqlx::query("INSERT INTO items (id, name) VALUES (?, 'Synthetic recovery item')")
                .bind(id)
                .execute(&mut connection)
                .await
                .unwrap();
        }
        fixture
    }

    async fn connect(&self) -> SqliteConnection {
        db::open_connection(&self.database).await.unwrap()
    }

    async fn startup(&self) -> AppContext {
        open_context(self.config.clone()).await.unwrap()
    }

    fn cli_startup(&self) {
        let mut mcp = Mcp::new(&self.config.data_dir);
        let response = mcp.tool("wardrobe.health", json!({}));
        assert_eq!(response["structuredContent"]["status"], "ok", "{response}");
    }

    fn file(&self, relative: &str) -> PathBuf {
        self.config.data_dir.join(relative)
    }

    fn write_private(&self, relative: &str, bytes: &[u8]) {
        let path = self.file(relative);
        let parent = path.parent().unwrap();
        DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(parent)
            .unwrap();
        OpenOptions::new()
            .write(true)
            .mode(0o600)
            .create_new(true)
            .open(&path)
            .unwrap()
            .write_all(bytes)
            .unwrap();
    }

    async fn record(&self, media_id: &str, item_id: &str, relative: &str) {
        sqlx::query(
            "INSERT INTO item_media (id, item_id, media_kind, relative_file_path, original_filename, mime_type, file_size_bytes)
             VALUES (?, ?, 'image', ?, 'fixture.png', 'image/png', ?)",
        )
        .bind(media_id)
        .bind(item_id)
        .bind(relative)
        .bind(PNG.len() as i64)
        .execute(&mut self.connect().await)
        .await
        .unwrap();
    }

    async fn intent(&self, media_id: &str, item_id: &str, final_path: &str, stage: &str) {
        sqlx::query(
            "INSERT INTO media_publications (media_id, item_id, final_path, stage_path)
             VALUES (?, ?, ?, ?)",
        )
        .bind(media_id)
        .bind(item_id)
        .bind(final_path)
        .bind(stage)
        .execute(&mut self.connect().await)
        .await
        .unwrap();
    }

    async fn queue_delete(&self, item_id: &str, relative: &str) {
        sqlx::query("INSERT INTO media_deletions (relative_path, item_id) VALUES (?, ?)")
            .bind(relative)
            .bind(item_id)
            .execute(&mut self.connect().await)
            .await
            .unwrap();
    }

    async fn queued_identity(&self, relative: &str) -> Option<String> {
        sqlx::query_scalar("SELECT file_identity FROM media_deletions WHERE relative_path = ?")
            .bind(relative)
            .fetch_one(&mut self.connect().await)
            .await
            .unwrap()
    }

    async fn counts(&self) -> (i64, i64, i64) {
        sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM item_media),
                    (SELECT COUNT(*) FROM media_publications),
                    (SELECT COUNT(*) FROM media_deletions)",
        )
        .fetch_one(&mut self.connect().await)
        .await
        .unwrap()
    }

    fn media_directory(&self) -> PathBuf {
        self.file(&format!("media/items/{GARMENT}"))
    }

    fn assert_empty_media_dir(&self) {
        let item = self.media_directory();
        assert!(!item.exists() || fs::read_dir(item).unwrap().next().is_none());
    }
}

fn paths(item_id: &str, stem: u128) -> (String, String) {
    (
        format!("media/items/{item_id}/media-{stem:032x}.png"),
        format!("media/items/{item_id}/.upload-{stem:032x}"),
    )
}

fn assert_file(path: &Path, expected: &[u8]) {
    assert_eq!(fs::read(path).unwrap(), expected);
    assert_eq!(fs::metadata(path).unwrap().nlink(), 1);
}

fn photo() -> NewItemMediaInput {
    NewItemMediaInput {
        media_kind: "image".into(),
        original_filename: Some("fixture.png".into()),
        mime_type: "image/png".into(),
        caption: None,
        bytes: PNG.to_vec(),
    }
}

#[tokio::test]
async fn startup_reconciles_every_publication_boundary_without_losing_committed_bytes() {
    let fixture = Recovery::new().await;
    let (never_published, staged_before_intent) = paths(GARMENT, 1);
    let (intent_final, intent_only) = paths(GARMENT, 2);
    let (half_published, paired_stage) = paths(GARMENT, 3);
    let (committed, committed_stage) = paths(GARMENT, 4);
    let (unlinked, unpublished_second) = paths(GARMENT, 5);
    let (committed_without_intent, committed_leftover_stage) = paths(GARMENT, 11);

    fixture.write_private(&staged_before_intent, PNG);
    fixture.write_private(&committed_leftover_stage, PNG);
    for (row, final_path, stage) in [
        ("intent-before-hardlink", &intent_final, &intent_only),
        ("intent-after-hardlink", &half_published, &paired_stage),
        ("intent-commit-confirmation", &committed, &committed_stage),
        ("same-uncommitted-batch", &unlinked, &unpublished_second),
    ] {
        fixture.write_private(stage, PNG);
        fixture.intent(row, GARMENT, final_path, stage).await;
    }
    for (stage, final_path) in [
        (&paired_stage, &half_published),
        (&committed_stage, &committed),
        (&committed_leftover_stage, &committed_without_intent),
    ] {
        fs::hard_link(fixture.file(stage), fixture.file(final_path)).unwrap();
    }
    fixture
        .record("intent-commit-confirmation", GARMENT, &committed)
        .await;
    fixture
        .record(
            "committed-after-intent-deletion",
            GARMENT,
            &committed_without_intent,
        )
        .await;
    assert_eq!(fixture.counts().await, (2, 4, 0));

    for _ in 0..2 {
        // A separate real process opens the same data after an interrupted request.
        fixture.cli_startup();
        for absent in [
            &never_published,
            &staged_before_intent,
            &intent_final,
            &intent_only,
            &half_published,
            &paired_stage,
            &committed_stage,
            &unlinked,
            &unpublished_second,
            &committed_leftover_stage,
        ] {
            assert!(!fixture.file(absent).exists(), "{absent}");
        }
        assert_file(&fixture.file(&committed), PNG);
        assert_file(&fixture.file(&committed_without_intent), PNG);
        assert_eq!(fixture.counts().await, (2, 0, 0));
    }

    let rest = Rest::new(fixture.startup().await).await;
    let listing = rest
        .json(
            "GET",
            &format!("/items/{GARMENT}/media"),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    assert_eq!(listing["media"].as_array().unwrap().len(), 2);
    let response = rest
        .router
        .clone()
        .oneshot(
            rest.request("GET", &format!("/{committed}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let downloaded = to_bytes(response.into_body(), 1024).await.unwrap();
    assert_eq!(&downloaded[..], PNG);
}

#[tokio::test]
async fn committed_stage_only_recovery_does_not_replace_an_existing_final_file() {
    let fixture = Recovery::new().await;
    let (missing_final, witness) = paths(GARMENT, 9);
    let (occupied_final, blocked_witness) = paths(GARMENT, 12);
    for (record, final_path, stage_path) in [
        ("committed-witness-only", &missing_final, &witness),
        (
            "committed-occupied-destination",
            &occupied_final,
            &blocked_witness,
        ),
    ] {
        fixture.write_private(stage_path, PNG);
        fixture
            .intent(record, GARMENT, final_path, stage_path)
            .await;
        fixture.record(record, GARMENT, final_path).await;
    }
    fixture.write_private(&occupied_final, JPG);

    for _ in 0..2 {
        fixture.cli_startup();
        assert_file(&fixture.file(&missing_final), PNG);
        assert!(!fixture.file(&witness).exists());
        assert_file(&fixture.file(&occupied_final), JPG);
        assert_file(&fixture.file(&blocked_witness), PNG);
        assert_eq!(fixture.counts().await, (2, 1, 0));
    }
}

#[tokio::test]
async fn rejected_upload_transaction_cleans_every_file_in_a_multi_file_request() {
    let fixture = Recovery::new().await;
    let rest = Rest::new(fixture.startup().await).await;
    for (name, operation, table, condition) in [
        ("block_intent", "INSERT", "media_publications", "1"),
        (
            "block_second_media",
            "INSERT",
            "item_media",
            "NEW.original_filename = 'second.png'",
        ),
        ("block_finalize", "DELETE", "media_publications", "1"),
    ] {
        let mut connection = fixture.connect().await;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TRIGGER {name} BEFORE {operation} ON {table} WHEN {condition}
             BEGIN SELECT RAISE(ABORT, 'fixture rejects SQL write'); END"
        )))
        .execute(&mut connection)
        .await
        .unwrap();
        drop(connection);

        let mut body = Vec::new();
        for filename in ["first.png", "second.png"] {
            write!(
                body,
                "--synthetic\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n"
            ).unwrap();
            body.extend_from_slice(PNG);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(b"--synthetic--\r\n");
        let response = rest
            .router
            .clone()
            .oneshot(
                rest.request("POST", &format!("/api/v1/items/{GARMENT}/media"))
                    .header(
                        header::CONTENT_TYPE,
                        "multipart/form-data; boundary=synthetic",
                    )
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let response: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 65_536).await.unwrap()).unwrap();
        assert_eq!(response["error"]["code"], "INTERNAL_ERROR");
        assert_eq!(fixture.counts().await.0, 0);

        sqlx::query(sqlx::AssertSqlSafe(format!("DROP TRIGGER {name}")))
            .execute(&mut fixture.connect().await)
            .await
            .unwrap();
        fixture.cli_startup();
        assert_eq!(fixture.counts().await, (0, 0, 0));
        fixture.assert_empty_media_dir();
    }
}

#[tokio::test]
async fn delete_preserves_duplicate_references_and_retries_failed_unlinks_on_restart() {
    let fixture = Recovery::new().await;
    let context = fixture.startup().await;
    let original = context
        .service
        .attach_item_media(GARMENT, photo())
        .await
        .unwrap();
    let path = fixture.file(&original.relative_file_path);

    fixture
        .record(
            "shared-legacy-reference",
            GARMENT,
            &original.relative_file_path,
        )
        .await;
    sqlx::query(
        "CREATE TRIGGER reject_fixture_delete BEFORE DELETE ON item_media
         BEGIN SELECT RAISE(ABORT, 'fixture rejects SQL delete'); END",
    )
    .execute(&mut fixture.connect().await)
    .await
    .unwrap();
    assert!(
        context
            .service
            .delete_item_media(GARMENT, &original.id)
            .await
            .is_err()
    );
    assert_file(&path, PNG);
    assert_eq!(fixture.counts().await, (2, 0, 0));

    sqlx::query("DROP TRIGGER reject_fixture_delete")
        .execute(&mut fixture.connect().await)
        .await
        .unwrap();
    context
        .service
        .delete_item_media(GARMENT, &original.id)
        .await
        .unwrap();
    fixture.cli_startup();
    assert_file(&path, PNG);
    assert_eq!(fixture.counts().await, (1, 0, 1));

    // A real directory at the expected file path makes unlink fail on every
    // platform. Preserve the staged bytes separately so the test loses none.
    let saved = fixture.file("fixture-retry-bytes.png");
    fs::rename(&path, &saved).unwrap();
    DirBuilder::new().mode(0o700).create(&path).unwrap();
    context
        .service
        .delete_item_media(GARMENT, "shared-legacy-reference")
        .await
        .unwrap();
    fixture.cli_startup();
    assert!(path.is_dir());
    assert_eq!(fixture.counts().await, (0, 0, 1));

    fs::remove_dir(&path).unwrap();
    fs::rename(saved, &path).unwrap();
    for _ in 0..2 {
        fixture.cli_startup();
        assert!(!path.exists());
        assert_eq!(fixture.counts().await, (0, 0, 0));
    }
}

#[tokio::test]
async fn deletion_checks_the_original_identity_across_restarts() {
    let fixture = Recovery::new().await;
    let context = fixture.startup().await;
    let original = context
        .service
        .attach_item_media(GARMENT, photo())
        .await
        .unwrap();
    let relative = &original.relative_file_path;
    let path = fixture.file(relative);
    let original_inode = fs::metadata(&path).unwrap().ino();

    // A surviving legacy row blocks cleanup after the first deletion commits.
    fixture
        .record("identity-obstruction", GARMENT, relative)
        .await;
    context
        .service
        .delete_item_media(GARMENT, &original.id)
        .await
        .unwrap();
    let identity = fixture
        .queued_identity(relative)
        .await
        .expect("known original identity");
    assert!(!identity.is_empty());
    assert_eq!(fixture.counts().await, (1, 0, 1));

    let preserved_original = fixture.file("original-upload-inode.png");
    fs::rename(&path, &preserved_original).unwrap();
    fixture.write_private(relative, JPG);
    let replacement_inode = fs::metadata(&path).unwrap().ino();
    assert_ne!(replacement_inode, original_inode);
    context
        .service
        .delete_item_media(GARMENT, "identity-obstruction")
        .await
        .unwrap();
    for _ in 0..2 {
        fixture.cli_startup();
        assert_file(&path, JPG);
        assert_eq!(fs::metadata(&path).unwrap().ino(), replacement_inode);
        assert_eq!(
            fixture.queued_identity(relative).await.as_deref(),
            Some(identity.as_str())
        );
        assert_eq!(fixture.counts().await, (0, 0, 1));
    }

    let replacement = fixture.file("preserved-replacement.jpg");
    fs::rename(&path, &replacement).unwrap();
    fs::rename(&preserved_original, &path).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().ino(), original_inode);
    fixture.cli_startup();
    assert!(!path.exists());
    assert_file(&replacement, JPG);
    assert_eq!(fixture.counts().await, (0, 0, 0));
}

#[tokio::test]
async fn recovery_keeps_present_files_without_a_delete_time_identity() {
    let fixture = Recovery::new().await;
    let (present, _) = paths(GARMENT, 13);
    let (absent, _) = paths(GARMENT, 14);
    fixture.write_private(&present, PNG);
    fixture.queue_delete(GARMENT, &present).await;
    fixture.queue_delete(GARMENT, &absent).await;

    for _ in 0..2 {
        fixture.cli_startup();
        assert_file(&fixture.file(&present), PNG);
        assert!(!fixture.file(&absent).exists());
        assert_eq!(fixture.counts().await, (0, 0, 1));
        assert_eq!(fixture.queued_identity(&present).await, None);
    }
}

#[tokio::test]
async fn unicode_path_aliases_preserve_media_until_the_last_live_row_is_removed() {
    let fixture = Recovery::new().await;
    let composed = format!("media/items/{GARMENT}/caf\u{e9}.png");
    let decomposed = format!("media/items/{GARMENT}/cafe\u{301}.png");
    fixture.write_private(&composed, PNG);
    let inode = fs::metadata(fixture.file(&composed)).unwrap().ino();
    if !fs::metadata(fixture.file(&decomposed)).is_ok_and(|metadata| metadata.ino() == inode) {
        // A filesystem can legitimately treat these spellings as different paths.
        return;
    }
    fixture.record("unicode-original", GARMENT, &composed).await;
    fixture.record("unicode-alias", GARMENT, &decomposed).await;
    let context = fixture.startup().await;
    context
        .service
        .delete_item_media(GARMENT, "unicode-original")
        .await
        .unwrap();
    fixture.cli_startup();
    assert_file(&fixture.file(&decomposed), PNG);
    assert_eq!(fixture.counts().await, (1, 0, 1));

    context
        .service
        .delete_item_media(GARMENT, "unicode-alias")
        .await
        .unwrap();
    fixture.cli_startup();
    assert!(!fixture.file(&composed).exists());
    assert!(!fixture.file(&decomposed).exists());
    assert_eq!(fixture.counts().await, (0, 0, 0));
}

#[tokio::test]
async fn whole_item_deletion_rolls_back_metadata_and_tags_if_the_removal_queue_fails() {
    let fixture = Recovery::new().await;
    let context = fixture.startup().await;
    let media = context
        .service
        .attach_item_media(GARMENT, photo())
        .await
        .unwrap();
    let path = fixture.file(&media.relative_file_path);
    let tag = context
        .service
        .register_physical_tag(NewPhysicalTag {
            tag_type: "nfc".into(),
            external_identifier: "recovery-fixture-tag".into(),
            label: None,
            bound_entity_type: "item".into(),
            bound_entity_id: GARMENT.into(),
            notes: None,
        })
        .await
        .unwrap();

    sqlx::query(
        "CREATE TRIGGER reject_removal_queue BEFORE INSERT ON media_deletions
         BEGIN SELECT RAISE(ABORT, 'fixture rejects removal intent'); END",
    )
    .execute(&mut fixture.connect().await)
    .await
    .unwrap();
    assert!(context.service.delete_item(GARMENT).await.is_err());
    assert_file(&path, PNG);
    assert_eq!(fixture.counts().await, (1, 0, 0));
    assert!(context.service.get_item(GARMENT).await.unwrap().is_some());
    assert!(
        context
            .service
            .get_physical_tag(&tag.id)
            .await
            .unwrap()
            .is_some()
    );

    sqlx::query("DROP TRIGGER reject_removal_queue")
        .execute(&mut fixture.connect().await)
        .await
        .unwrap();
    context.service.delete_item(GARMENT).await.unwrap();
    fixture.cli_startup();
    assert!(!path.exists());
    assert_eq!(fixture.counts().await, (0, 0, 0));
    assert!(context.service.get_item(GARMENT).await.unwrap().is_none());
    assert!(
        context
            .service
            .get_physical_tag(&tag.id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(context.service.get_item(OTHER).await.unwrap().is_some());
}

#[tokio::test]
async fn recovery_refuses_foreign_paths_and_retains_unrelated_file_on_publish_collision() {
    let fixture = Recovery::new().await;
    let (other_path, _) = paths(OTHER, 6);
    let (occupied_path, stage) = paths(GARMENT, 7);
    fixture.write_private(&other_path, PNG);
    fixture.write_private(&occupied_path, JPG);
    fixture.write_private(&stage, PNG);
    let (_, linked_stage) = paths(GARMENT, 10);
    fixture.write_private(&linked_stage, PNG);
    let alias = fixture.file("outside-managed-path.png");
    fs::hard_link(fixture.file(&linked_stage), &alias).unwrap();
    fixture.queue_delete(GARMENT, &other_path).await;
    fixture
        .intent("collision-fixture", GARMENT, &occupied_path, &stage)
        .await;

    for _ in 0..2 {
        fixture.cli_startup();
        assert_file(&fixture.file(&other_path), PNG);
        assert_file(&fixture.file(&occupied_path), JPG);
        assert_eq!(fs::read(&alias).unwrap(), PNG);
        assert_eq!(fs::read(fixture.file(&linked_stage)).unwrap(), PNG);
        assert_eq!(fs::metadata(&alias).unwrap().nlink(), 2);
        let (media, _, deletions) = fixture.counts().await;
        assert_eq!(media, 0);
        assert_eq!(
            deletions, 1,
            "foreign deletion remains visible for diagnosis"
        );
    }
}

#[tokio::test]
async fn stale_stage_is_recovered_only_after_the_cross_process_writer_lock_releases() {
    let fixture = Recovery::new().await;
    let (absent_destination, stage) = paths(GARMENT, 8);
    fixture.write_private(&stage, PNG);
    let caption = format!("media/.caption-{:032x}", 15);
    let unrelated = "media/.caption-local-notes";
    fixture.write_private(&caption, b"Synthetic caption stage");
    fixture.write_private(unrelated, b"Unrelated fixture file");
    fixture
        .intent("active-lock-fixture", GARMENT, &absent_destination, &stage)
        .await;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .mode(0o600)
        .create(true)
        .truncate(false)
        .open(fixture.file("media/.recovery.lock"))
        .unwrap();
    lock.lock_shared().unwrap();

    fixture.cli_startup();
    assert_file(&fixture.file(&stage), PNG);
    assert_file(&fixture.file(&caption), b"Synthetic caption stage");
    assert_eq!(fixture.counts().await, (0, 1, 0));
    drop(lock);

    for _ in 0..2 {
        fixture.cli_startup();
        assert!(!fixture.file(&stage).exists());
        assert!(!fixture.file(&absent_destination).exists());
        assert!(!fixture.file(&caption).exists());
        assert_file(&fixture.file(unrelated), b"Unrelated fixture file");
        assert_eq!(fixture.counts().await, (0, 0, 0));
    }
}
