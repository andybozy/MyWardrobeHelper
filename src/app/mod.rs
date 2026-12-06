mod authority;
mod legacy_authority;
mod storage_permissions;
pub use legacy_authority::{repair_legacy_ca, restore_legacy_ca};
pub(crate) mod device_listener;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::config::AppConfig;
use crate::db;
use crate::domain::{Item, ItemMedia, Location, Movement, PhysicalTag, Trip, TripItem};
use crate::error::{AppError, AppResult, io_error_path};
use crate::infra::{
    CodexItemAnalyzer, LogLevel, MediaStorage, RecentIssue, TrustedDeviceAuthority,
    global_log_level, global_log_paths, log_operation, private_fs, read_recent_issues,
};
use crate::repositories::SqliteWardrobeRepository;
use crate::services::WardrobeService;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppLayout {
    pub root: PathBuf,
    pub database_file: PathBuf,
    pub media_root: PathBuf,
    pub item_media_root: PathBuf,
    pub backups_root: PathBuf,
    pub exports_root: PathBuf,
    pub logs_root: PathBuf,
    pub operations_log_file: PathBuf,
    pub audit_log_file: PathBuf,
    pub certs_root: PathBuf,
    pub ca_cert_file: PathBuf,
    pub ca_key_file: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitReport {
    pub layout: AppLayout,
    pub created_database_file: bool,
    pub applied_migration_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupReport {
    pub backup_file: PathBuf,
    pub media_included: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportReport {
    pub export_file: PathBuf,
    pub item_count: usize,
    pub location_count: usize,
    pub trip_count: usize,
    pub physical_tag_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServePlan {
    pub layout: AppLayout,
    pub bind_url: String,
    pub local_url: String,
    pub lan_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AppContext {
    pub config: AppConfig,
    pub layout: AppLayout,
    pub service: WardrobeService,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctorReport {
    pub layout: AppLayout,
    pub checks: Vec<DoctorCheck>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctorCheck {
    pub status: CheckStatus,
    pub label: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

impl AppLayout {
    pub fn from_data_dir(data_dir: impl Into<PathBuf>) -> Self {
        let root = data_dir.into();
        let media_root = root.join("media");
        let item_media_root = media_root.join("items");
        let backups_root = root.join("backups");
        let exports_root = root.join("exports");
        let certs_root = root.join("certs");
        let log_paths = global_log_paths(&root);

        Self {
            database_file: root.join("wardrobe.sqlite3"),
            root,
            media_root,
            item_media_root,
            backups_root,
            exports_root,
            logs_root: log_paths.root,
            operations_log_file: log_paths.operations_log_file,
            audit_log_file: log_paths.audit_log_file,
            ca_cert_file: certs_root.join("ca-cert.pem"),
            ca_key_file: certs_root.join("ca-key.pem"),
            certs_root,
        }
    }

    pub async fn init(&self) -> AppResult<InitReport> {
        private_fs::create_dir_all(&self.root)
            .map_err(io_error_path("create data directory", &self.root))?;
        private_fs::create_dir_all(&self.media_root)
            .map_err(io_error_path("create media directory", &self.media_root))?;
        private_fs::create_dir_all(&self.item_media_root).map_err(io_error_path(
            "create item media directory",
            &self.item_media_root,
        ))?;
        private_fs::create_dir_all(&self.backups_root).map_err(io_error_path(
            "create backups directory",
            &self.backups_root,
        ))?;
        private_fs::create_dir_all(&self.exports_root).map_err(io_error_path(
            "create exports directory",
            &self.exports_root,
        ))?;
        private_fs::create_dir_all(&self.logs_root)
            .map_err(io_error_path("create logs directory", &self.logs_root))?;
        TrustedDeviceAuthority::ensure_directory(&self.root)?;

        let created_database_file = !self.database_file.exists();
        let migration_report = db::migrate_database(&self.database_file).await?;

        Ok(InitReport {
            layout: self.clone(),
            created_database_file,
            applied_migration_count: migration_report.applied_migration_count,
        })
    }

    pub fn require_initialized(&self) -> AppResult<()> {
        if !self.root.is_dir() {
            return Err(AppError::not_initialized(
                &self.root,
                "missing data directory; run `cargo run -- init`",
            ));
        }

        if !self.database_file.is_file() {
            return Err(AppError::not_initialized(
                &self.root,
                format!(
                    "missing database file {}; run `cargo run -- init`",
                    self.database_file.display()
                ),
            ));
        }

        for required_dir in [
            &self.item_media_root,
            &self.backups_root,
            &self.exports_root,
        ] {
            if !required_dir.is_dir() {
                return Err(AppError::not_initialized(
                    &self.root,
                    format!(
                        "missing directory {}; run `cargo run -- init`",
                        required_dir.display()
                    ),
                ));
            }
        }

        Ok(())
    }
}

impl DoctorReport {
    pub fn has_failures(&self) -> bool {
        self.checks
            .iter()
            .any(|check| check.status == CheckStatus::Fail)
    }
}

pub async fn init_app(config: &AppConfig) -> AppResult<InitReport> {
    log_operation(
        LogLevel::Info,
        "app.init",
        "Initializing application data directory",
        serde_json::json!({
            "data_dir": config.data_dir.display().to_string(),
            "log_level": config.log_level.as_str(),
        }),
    );
    AppLayout::from_data_dir(config.data_dir.clone())
        .init()
        .await
}

pub async fn open_context(config: AppConfig) -> AppResult<AppContext> {
    open_context_with_options(config, true).await
}

pub async fn open_context_after_init(config: AppConfig) -> AppResult<AppContext> {
    open_context_with_options(config, false).await
}

async fn open_context_with_options(
    config: AppConfig,
    apply_pending_migrations: bool,
) -> AppResult<AppContext> {
    let layout = AppLayout::from_data_dir(config.data_dir.clone());
    layout.require_initialized()?;
    private_fs::ensure_directory(&layout.root)
        .map_err(io_error_path("validate data directory", &layout.root))?;
    private_fs::create_dir_all(&layout.logs_root)
        .map_err(io_error_path("prepare logs directory", &layout.logs_root))?;
    if apply_pending_migrations {
        db::migrate_database(&layout.database_file).await?;
    }
    ensure_schema_ready(&layout).await?;

    let repository = SqliteWardrobeRepository::new(layout.database_file.clone());
    let service = WardrobeService::new(
        repository,
        MediaStorage::new(layout.root.clone()),
        CodexItemAnalyzer::new(layout.root.join("codex")),
        authority::load(&layout).await?,
    );

    Ok(AppContext {
        config,
        layout,
        service,
    })
}

pub(crate) fn lock_runtime(config: &AppConfig) -> AppResult<fs::File> {
    private_fs::create_dir_all(&config.data_dir).map_err(io_error_path(
        "prepare runtime data directory",
        &config.data_dir,
    ))?;
    runtime_lock(config, false)
}

pub(crate) fn lock_offline(config: &AppConfig) -> AppResult<fs::File> {
    private_fs::ensure_directory(&config.data_dir).map_err(io_error_path(
        "validate offline data directory",
        &config.data_dir,
    ))?;
    runtime_lock(config, true)
}

fn runtime_lock(config: &AppConfig, offline: bool) -> AppResult<fs::File> {
    let path = config.data_dir.join(".runtime.lock");
    let file = private_fs::open_options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(io_error_path("open runtime lock", &path))?;
    private_fs::check_file_handle(&file).map_err(io_error_path("validate runtime lock", &path))?;
    let result = if offline {
        file.try_lock()
    } else {
        file.try_lock_shared()
    };
    match result {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => Err(AppError::config(
            "the data directory is busy; stop running wardrobe servers and retry the offline operation",
        )),
        Err(std::fs::TryLockError::Error(error)) => {
            Err(AppError::io("lock wardrobe runtime", error))
        }
    }
}

pub fn repair_storage_permissions(config: &AppConfig) -> DoctorReport {
    let layout = AppLayout::from_data_dir(config.data_dir.clone());
    let checks = storage_permissions::inspect(&layout, true);
    DoctorReport { layout, checks }
}

pub async fn doctor(config: &AppConfig) -> DoctorReport {
    let layout = AppLayout::from_data_dir(config.data_dir.clone());
    let mut checks = storage_permissions::inspect(&layout, false);
    let unsafe_paths = checks.iter().any(|check| check.status == CheckStatus::Fail);

    if unsafe_paths {
        return DoctorReport { layout, checks };
    }
    if layout.root.is_dir() {
        checks.push(pass(
            "data_dir",
            format!("data directory is ready at {}", layout.root.display()),
        ));
    } else {
        checks.push(fail(
            "data_dir",
            format!(
                "data directory does not exist at {}; run `cargo run -- init`",
                layout.root.display()
            ),
        ));
    }

    checks.push(check_file(
        "database_file",
        &layout.database_file,
        "database file exists",
        "database file is missing; run `cargo run -- init`",
    ));

    checks.push(check_directory(
        "media_dir",
        &layout.item_media_root,
        "item media directory exists",
        "item media directory is missing; run `cargo run -- init`",
    ));

    checks.push(check_directory(
        "backups_dir",
        &layout.backups_root,
        "backups directory exists",
        "backups directory is missing; run `cargo run -- init`",
    ));

    checks.push(check_directory(
        "exports_dir",
        &layout.exports_root,
        "exports directory exists",
        "exports directory is missing; run `cargo run -- init`",
    ));

    checks.push(check_directory(
        "logs_dir",
        &layout.logs_root,
        "logs directory exists",
        "logs directory is missing; run `cargo run -- init` or start a normal command",
    ));

    if layout.root.is_dir() && layout.database_file.is_file() {
        match db::check_storage(&layout.database_file) {
            Ok(_) => checks.push(pass(
                "database_access",
                format!(
                    "database file is readable and writable at {}",
                    layout.database_file.display()
                ),
            )),
            Err(error) => checks.push(fail(
                "database_access",
                format!(
                    "database file is not accessible at {}: {}",
                    layout.database_file.display(),
                    error
                ),
            )),
        }
    } else {
        checks.push(fail(
            "database_access",
            "database file access check skipped because initialization is incomplete".to_string(),
        ));
    }

    if layout.database_file.is_file() {
        match db::schema_status(&layout.database_file).await {
            Ok(status) if status.missing_tables.is_empty() => checks.push(pass(
                "schema",
                format!(
                    "database schema is ready with {} applied migration(s)",
                    status.applied_migration_count
                ),
            )),
            Ok(status) => checks.push(fail(
                "schema",
                format!(
                    "database schema is incomplete; missing tables: {}. Re-run `cargo run -- init`",
                    status.missing_tables.join(", ")
                ),
            )),
            Err(error) => checks.push(fail(
                "schema",
                format!("database schema check failed: {error}"),
            )),
        }
    } else {
        checks.push(fail(
            "schema",
            "database schema check skipped because the database file is missing".to_string(),
        ));
    }

    match open_context_after_init(config.clone()).await {
        Ok(context) => {
            match context.service.health().await {
                Ok(health) => checks.push(pass(
                    "service_health",
                    format!(
                        "service layer can read wardrobe counts (items: {}, locations: {}, trips: {})",
                        health.item_count, health.location_count, health.trip_count
                    ),
                )),
                Err(error) => checks.push(fail(
                    "service_health",
                    format!("service layer health check failed: {error}"),
                )),
            }

            match context.service.codex_item_analysis_status().await {
                Ok(message) => checks.push(pass(
                    "codex_analysis",
                    format!("codex photo analysis is available: {message}"),
                )),
                Err(error) => checks.push(warn(
                    "codex_analysis",
                    format!("codex photo analysis is not ready: {error}"),
                )),
            }
        }
        Err(error) => {
            checks.push(fail(
                "service_health",
                format!("app context could not open the shared service layer: {error}"),
            ));
            checks.push(warn(
                "codex_analysis",
                format!("codex photo analysis readiness check skipped: {error}"),
            ));
        }
    }

    checks.push(pass(
        "server_config",
        format!(
            "runtime bind configuration resolved to {} with local URL {}",
            config.bind_url(),
            config.local_url()
        ),
    ));

    checks.push(pass(
        "transport_status",
        "HTTP UI and JSON API are active on this server; embedded MCP is implemented via `mcp serve` or the unified `run` startup."
            .to_string(),
    ));

    let log_level = global_log_level()
        .unwrap_or(config.log_level)
        .as_str()
        .to_string();
    checks.push(pass(
        "logging",
        format!(
            "operational logs: {} ; audit logs: {} ; level: {}",
            layout.operations_log_file.display(),
            layout.audit_log_file.display(),
            log_level
        ),
    ));

    match recent_operational_issues(config, 5) {
        Ok(issues) if issues.is_empty() => checks.push(pass(
            "recent_issues",
            "no recent warn/error or failed request/tool records were found".to_string(),
        )),
        Ok(issues) => {
            let latest = &issues[0];
            let request_note = latest
                .request_id
                .as_ref()
                .map(|request_id| format!(" (request {request_id})"))
                .unwrap_or_default();
            checks.push(warn(
                "recent_issues",
                format!("latest recent issue: {}{}", latest.summary, request_note),
            ));
        }
        Err(error) => checks.push(warn(
            "recent_issues",
            format!("recent issue summary could not be loaded: {error}"),
        )),
    }

    DoctorReport { layout, checks }
}

pub fn recent_operational_issues(config: &AppConfig, limit: usize) -> AppResult<Vec<RecentIssue>> {
    let layout = AppLayout::from_data_dir(config.data_dir.clone());
    read_recent_issues(&layout.operations_log_file, limit)
}

pub async fn plan_serve(config: &AppConfig) -> AppResult<ServePlan> {
    let layout = AppLayout::from_data_dir(config.data_dir.clone());
    layout.require_initialized()?;
    ensure_schema_ready(&layout).await?;

    Ok(ServePlan {
        bind_url: config.bind_url(),
        local_url: config.local_url(),
        lan_url: config.lan_url(),
        layout,
    })
}

pub async fn create_backup(config: &AppConfig) -> AppResult<BackupReport> {
    let layout = AppLayout::from_data_dir(config.data_dir.clone());
    layout.require_initialized()?;
    ensure_schema_ready(&layout).await?;

    let backup_file = layout
        .backups_root
        .join(format!("wardrobe-{}.sqlite3", unix_timestamp_millis()));
    private_fs::ensure_directory(&layout.backups_root).map_err(io_error_path(
        "validate backup directory",
        &layout.backups_root,
    ))?;
    let mut source = private_fs::open_read(&layout.database_file)
        .map_err(io_error_path("open SQLite source", &layout.database_file))?;
    let mut target = private_fs::open_options()
        .write(true)
        .create_new(true)
        .open(&backup_file)
        .map_err(io_error_path(
            "create private database backup",
            &backup_file,
        ))?;
    if let Err(error) = std::io::copy(&mut source, &mut target) {
        drop(target);
        let _ = fs::remove_file(&backup_file);
        return Err(io_error_path("write database backup", &backup_file)(error));
    }

    log_operation(
        LogLevel::Info,
        "app.backup",
        "Created SQLite backup",
        serde_json::json!({
            "database_file": layout.database_file.display().to_string(),
            "backup_file": backup_file.display().to_string(),
        }),
    );

    Ok(BackupReport {
        backup_file,
        media_included: false,
    })
}

pub async fn export_layout(config: &AppConfig) -> AppResult<ExportReport> {
    let context = open_context(config.clone()).await?;
    let layout = context.layout.clone();

    let export_file = layout
        .exports_root
        .join(format!("wardrobe-export-{}.json", unix_timestamp_millis()));
    let export_bundle = build_export_bundle(&context).await?;
    let payload = serde_json::to_vec_pretty(&export_bundle)
        .map_err(|error| AppError::config(format!("serialize export JSON: {error}")))?;
    private_fs::ensure_directory(&layout.exports_root).map_err(io_error_path(
        "validate export directory",
        &layout.exports_root,
    ))?;
    private_fs::write_new(&export_file, &payload)
        .map_err(io_error_path("write private export file", &export_file))?;

    log_operation(
        LogLevel::Info,
        "app.export",
        "Wrote structured wardrobe export",
        serde_json::json!({
            "export_file": export_file.display().to_string(),
            "data_dir": layout.root.display().to_string(),
        }),
    );

    Ok(ExportReport {
        export_file,
        item_count: export_bundle.items.len(),
        location_count: export_bundle.locations.len(),
        trip_count: export_bundle.trips.len(),
        physical_tag_count: export_bundle.physical_tags.len(),
    })
}

#[derive(Debug, Serialize)]
struct ExportBundle {
    generated_at_unix_seconds: u64,
    data_dir: String,
    database_file: String,
    media_root: String,
    notes: ExportNotes,
    items: Vec<Item>,
    item_media: Vec<ItemMedia>,
    locations: Vec<Location>,
    movements: Vec<Movement>,
    trips: Vec<Trip>,
    trip_items: Vec<TripItem>,
    physical_tags: Vec<PhysicalTag>,
}

#[derive(Debug, Serialize)]
struct ExportNotes {
    media_files_included: bool,
    media_files_description: &'static str,
}

async fn build_export_bundle(context: &AppContext) -> AppResult<ExportBundle> {
    let items = context.service.list_items().await?;
    let locations = context.service.list_locations().await?;
    let trips = context.service.list_trips().await?;
    let physical_tags = context.service.list_physical_tags().await?;

    let mut item_media = Vec::new();
    let mut movements = Vec::new();
    for item in &items {
        item_media.extend(context.service.list_item_media(&item.id).await?);
        movements.extend(context.service.get_item_movements(&item.id).await?);
    }

    let mut trip_items = Vec::new();
    for trip in &trips {
        trip_items.extend(context.service.list_trip_items(&trip.id).await?);
    }

    Ok(ExportBundle {
        generated_at_unix_seconds: unix_timestamp_secs(),
        data_dir: context.layout.root.display().to_string(),
        database_file: context.layout.database_file.display().to_string(),
        media_root: context.layout.media_root.display().to_string(),
        notes: ExportNotes {
            media_files_included: false,
            media_files_description: "This export includes media metadata only. Media files remain on disk under media/items/.",
        },
        items,
        item_media,
        locations,
        movements,
        trips,
        trip_items,
        physical_tags,
    })
}

fn check_file(
    label: &'static str,
    path: &Path,
    success_message: &str,
    failure_message: &str,
) -> DoctorCheck {
    if path.is_file() {
        pass(label, format!("{success_message} at {}", path.display()))
    } else {
        fail(label, failure_message.to_string())
    }
}

fn check_directory(
    label: &'static str,
    path: &Path,
    success_message: &str,
    failure_message: &str,
) -> DoctorCheck {
    if path.is_dir() {
        pass(label, format!("{success_message} at {}", path.display()))
    } else {
        fail(label, failure_message.to_string())
    }
}

fn pass(label: &'static str, message: String) -> DoctorCheck {
    DoctorCheck {
        status: CheckStatus::Pass,
        label,
        message,
    }
}

fn warn(label: &'static str, message: String) -> DoctorCheck {
    DoctorCheck {
        status: CheckStatus::Warn,
        label,
        message,
    }
}

fn fail(label: &'static str, message: String) -> DoctorCheck {
    DoctorCheck {
        status: CheckStatus::Fail,
        label,
        message,
    }
}

async fn ensure_schema_ready(layout: &AppLayout) -> AppResult<()> {
    let status = db::schema_status(&layout.database_file).await?;
    if status.missing_tables.is_empty() {
        Ok(())
    } else {
        Err(AppError::not_initialized(
            &layout.root,
            format!(
                "database schema is incomplete; missing tables: {}. Run `cargo run -- init`",
                status.missing_tables.join(", ")
            ),
        ))
    }
}

fn unix_timestamp_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn unix_timestamp_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppConfig, DEFAULT_HOST, DEFAULT_PORT};
    use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode};
    use sqlx::{Connection, SqliteConnection};
    use std::env;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[tokio::test]
    async fn init_creates_expected_layout() {
        let sandbox = TestSandbox::new();
        let config = sandbox.config();

        let report = init_app(&config).await.expect("init should succeed");

        assert_eq!(report.layout.root, sandbox.data_dir);
        assert!(report.layout.database_file.is_file());
        assert!(report.layout.item_media_root.is_dir());
        assert!(report.layout.backups_root.is_dir());
        assert!(report.layout.exports_root.is_dir());
        assert!(report.applied_migration_count >= 1);
    }

    #[tokio::test]
    async fn doctor_reports_missing_initialization() {
        let sandbox = TestSandbox::new();
        let report = doctor(&sandbox.config()).await;

        assert!(report.has_failures());
        assert!(report.checks.iter().any(|check| check.label == "data_dir"));
    }

    #[tokio::test]
    async fn doctor_reports_current_transport_surface() {
        let sandbox = TestSandbox::new();
        let config = sandbox.config();
        init_app(&config).await.expect("init should succeed");

        let report = doctor(&config).await;
        let transport = report
            .checks
            .iter()
            .find(|check| check.label == "transport_status")
            .expect("transport status check should exist");

        assert_eq!(transport.status, CheckStatus::Pass);
        assert!(
            transport
                .message
                .contains("HTTP UI and JSON API are active")
        );
        assert!(transport.message.contains("mcp serve"));
        assert!(transport.message.contains("run"));
    }

    #[tokio::test]
    async fn doctor_reports_recent_issue_summary() {
        let sandbox = TestSandbox::new();
        let config = sandbox.config();
        init_app(&config).await.expect("init should succeed");

        let layout = AppLayout::from_data_dir(config.data_dir.clone());
        std::fs::write(
            &layout.operations_log_file,
            "{\"timestamp_unix_ms\":1,\"stream\":\"operations\",\"surface\":\"api\",\"level\":\"warn\",\"target\":\"http.request\",\"message\":\"HTTP request completed\",\"request_id\":\"http-1\",\"method\":\"POST\",\"path\":\"/api/v1/items/analyze-photo\",\"status\":400,\"error_code\":\"NO_IMAGE_FILE\"}\n",
        )
        .expect("write operations log");

        let report = doctor(&config).await;
        let recent = report
            .checks
            .iter()
            .find(|check| check.label == "recent_issues")
            .expect("recent issues check should exist");

        assert_eq!(recent.status, CheckStatus::Warn);
        assert!(recent.message.contains("NO_IMAGE_FILE"));
        assert!(recent.message.contains("http-1"));
    }

    #[tokio::test]
    async fn backup_and_export_require_initialization() {
        let sandbox = TestSandbox::new();
        let backup_error = create_backup(&sandbox.config())
            .await
            .expect_err("backup should fail");
        let export_error = export_layout(&sandbox.config())
            .await
            .expect_err("export should fail");

        assert!(matches!(backup_error, AppError::NotInitialized { .. }));
        assert!(matches!(export_error, AppError::NotInitialized { .. }));
    }

    #[tokio::test]
    async fn backup_and_export_succeed_after_initialization() {
        let sandbox = TestSandbox::new();
        init_app(&sandbox.config())
            .await
            .expect("init should succeed");

        let backup = create_backup(&sandbox.config())
            .await
            .expect("backup should succeed");
        let export = export_layout(&sandbox.config())
            .await
            .expect("export should succeed");

        assert!(backup.backup_file.is_file());
        assert!(export.export_file.is_file());
    }

    #[tokio::test]
    async fn export_contains_structured_records() {
        let sandbox = TestSandbox::new();
        let config = sandbox.config();
        init_app(&config).await.expect("init should succeed");

        let context = open_context(config.clone()).await.expect("open context");
        let item = context
            .service
            .create_item(crate::domain::NewItem {
                name: "Export Blazer".to_string(),
                category: Some("Outerwear".to_string()),
                subcategory: None,
                brand: None,
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: Some("Summer".to_string()),
                usage_contexts: Vec::new(),
                formality: None,
                status: Some("ready".to_string()),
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
            })
            .await
            .expect("create item");
        let _ = context
            .service
            .register_physical_tag(crate::domain::NewPhysicalTag {
                tag_type: "nfc".to_string(),
                external_identifier: "export-tag-001".to_string(),
                label: Some("Export Tag".to_string()),
                bound_entity_type: "item".to_string(),
                bound_entity_id: item.id,
                notes: None,
            })
            .await
            .expect("register tag");

        let report = export_layout(&config).await.expect("export should succeed");
        let payload = fs::read_to_string(&report.export_file).expect("read export file");

        assert!(payload.contains("\"items\""));
        assert!(payload.contains("\"physical_tags\""));
        assert!(payload.contains("Export Blazer"));
        assert!(payload.contains("export-tag-001"));
    }

    #[test]
    fn concurrent_enrollment_uses_one_ca_and_never_rotates_an_incomplete_pair() {
        let sandbox = TestSandbox::new();
        std::fs::create_dir_all(&sandbox.data_dir).unwrap();
        let authority = TrustedDeviceAuthority::new(&sandbox.data_dir);
        let anchors: Vec<_> = std::thread::scope(|scope| {
            let callers: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| authority.issue_device_certificate("Synthetic device")))
                .collect();
            callers
                .into_iter()
                .map(|caller| caller.join().unwrap().unwrap().ca_certificate_pem)
                .collect()
        });
        assert!(anchors.iter().all(|anchor| anchor == &anchors[0]));
        let layout = AppLayout::from_data_dir(sandbox.data_dir.clone());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&layout.ca_key_file)
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        std::fs::remove_file(&layout.ca_key_file).unwrap();
        assert!(
            authority
                .issue_device_certificate("Another fixture")
                .is_err()
        );
        assert!(!layout.ca_key_file.exists());
        assert!(std::fs::read_to_string(&layout.ca_cert_file).unwrap() == anchors[0]);
    }

    #[tokio::test]
    async fn operator_bootstrap_rotates_expires_and_is_single_use() {
        use crate::services::operator_login::{consume, issue};
        let sandbox = TestSandbox::new();
        let db_path = init_app(&sandbox.config())
            .await
            .unwrap()
            .layout
            .database_file;
        let old = issue(&db_path).await.unwrap();
        let current = issue(&db_path).await.unwrap();
        assert!(!consume(&db_path, &old).await.unwrap());
        assert!(!consume(&db_path, "").await.unwrap());
        let (first, second) =
            tokio::join!(consume(&db_path, &current), consume(&db_path, &current));
        assert_ne!(first.unwrap(), second.unwrap());
        assert!(!consume(&db_path, &current).await.unwrap());
        let expired = issue(&db_path).await.unwrap();
        let mut connection = db::open_connection(&db_path).await.unwrap();
        sqlx::query("UPDATE operator_login SET expires_at = unixepoch() - 1")
            .execute(&mut connection)
            .await
            .unwrap();
        assert!(!consume(&db_path, &expired).await.unwrap());
    }

    #[tokio::test]
    async fn open_context_applies_pending_migrations_for_existing_data_dir() {
        let sandbox = TestSandbox::new();
        let config = sandbox.config();
        let layout = AppLayout::from_data_dir(config.data_dir.clone());

        std::fs::create_dir_all(&layout.item_media_root).expect("create item media dir");
        std::fs::create_dir_all(&layout.backups_root).expect("create backups dir");
        std::fs::create_dir_all(&layout.exports_root).expect("create exports dir");
        TrustedDeviceAuthority::ensure_directory(&layout.root).expect("create certs dir");

        let options = SqliteConnectOptions::new()
            .filename(&layout.database_file)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal);
        let mut connection = SqliteConnection::connect_with(&options)
            .await
            .expect("connect sqlite");

        sqlx::raw_sql(include_str!("../../migrations/0001_initial_schema.sql"))
            .execute(&mut connection)
            .await
            .expect("apply first migration manually");
        sqlx::raw_sql(
            "CREATE TABLE _sqlx_migrations (
                version BIGINT PRIMARY KEY,
                description TEXT NOT NULL,
                installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
                success BOOLEAN NOT NULL,
                checksum BLOB NOT NULL,
                execution_time BIGINT NOT NULL
            );",
        )
        .execute(&mut connection)
        .await
        .expect("create sqlx migrations table");
        sqlx::query(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
             VALUES (?, ?, ?, X'69E055AC644254084E0006E5E403099F647357CA913B97E03A3CBBADED3CE54EFC25B7EB440CED80CE069C6710A7A1CA', ?)",
        )
        .bind(1_i64)
        .bind("initial schema")
        .bind(true)
        .bind(0_i64)
        .execute(&mut connection)
        .await
        .expect("record first migration");
        connection.close().await.expect("close sqlite");

        let repair = repair_storage_permissions(&config);
        if cfg!(unix) {
            assert!(
                !repair.has_failures(),
                "repair synthetic legacy database permissions"
            );
        }

        let context = open_context(config.clone())
            .await
            .expect("open context with auto-migrate");
        let status = db::schema_status(&context.layout.database_file)
            .await
            .expect("read migrated schema status");

        assert_eq!(
            status.applied_migration_count,
            sqlx::migrate!().iter().count()
        );
        assert!(
            context
                .service
                .list_items()
                .await
                .expect("list items after migrate")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn open_context_recreates_runtime_dirs_without_requiring_reinit() {
        let sandbox = TestSandbox::new();
        let config = sandbox.config();
        init_app(&config).await.expect("init should succeed");

        let layout = AppLayout::from_data_dir(config.data_dir.clone());
        std::fs::remove_dir_all(&layout.logs_root).expect("remove logs dir");
        std::fs::remove_dir_all(&layout.certs_root).expect("remove certs dir");

        let context = open_context(config)
            .await
            .expect("open context should succeed");

        assert!(context.layout.logs_root.is_dir());
        assert!(context.layout.certs_root.is_dir());
    }

    struct TestSandbox {
        root: PathBuf,
        data_dir: PathBuf,
    }

    impl TestSandbox {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);

            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let root = env::temp_dir().join(format!(
                "mywardrobehelper-sec003-{}-{}",
                std::process::id(),
                unique
            ));

            Self {
                data_dir: root.join("data"),
                root,
            }
        }

        fn config(&self) -> AppConfig {
            AppConfig {
                host: DEFAULT_HOST.to_string(),
                port: DEFAULT_PORT,
                data_dir: self.data_dir.clone(),
                log_level: crate::infra::LogLevel::Info,
            }
        }
    }

    impl Drop for TestSandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}
