use std::fs::{self, File};
use std::future::Future;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::error::{AppError, AppResult};

use super::private_fs;

pub const ENV_LOG_LEVEL: &str = "MYWARDROBEHELPER_LOG_LEVEL";
const OPERATIONS_LOG_FILE_NAME: &str = "operations.log";
const AUDIT_LOG_FILE_NAME: &str = "audit.log";
const LOG_LOCK_FILE_NAME: &str = ".logger.lock";
const REDACTED: &str = "[REDACTED]";
const ROTATE_AFTER_BYTES: u64 = 5 * 1024 * 1024;
const ROTATED_FILE_COUNT: usize = 3;

static GLOBAL_LOGGER: OnceLock<AppLogger> = OnceLock::new();
static REQUEST_COUNTER: AtomicU64 = AtomicU64::new(0);

tokio::task_local! {
    static TRANSPORT_SURFACE: &'static str;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogPaths {
    pub root: PathBuf,
    pub operations_log_file: PathBuf,
    pub audit_log_file: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentIssue {
    pub timestamp_unix_ms: u64,
    pub level: String,
    pub surface: String,
    pub target: String,
    pub summary: String,
    pub request_id: Option<String>,
}

pub struct AppLogger {
    level: LogLevel,
    paths: LogPaths,
    rotation_lock: Mutex<File>,
}

#[derive(Debug, Clone)]
pub struct ResponseLogContext {
    pub error_code: String,
    pub sanitized_cause: Option<String>,
}

impl LogLevel {
    pub fn parse(value: &str) -> AppResult<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "error" => Ok(Self::Error),
            "warn" | "warning" => Ok(Self::Warn),
            "info" => Ok(Self::Info),
            "debug" => Ok(Self::Debug),
            other => Err(AppError::config(format!(
                "log level must be one of error, warn, info, or debug; got `{other}`"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }

    fn allows(self, level: Self) -> bool {
        self >= level
    }
}

impl LogPaths {
    pub fn from_data_dir(data_dir: &Path) -> Self {
        let root = data_dir.join("logs");
        Self {
            operations_log_file: root.join(OPERATIONS_LOG_FILE_NAME),
            audit_log_file: root.join(AUDIT_LOG_FILE_NAME),
            root,
        }
    }
}

impl AppLogger {
    pub fn new(paths: LogPaths, level: LogLevel) -> AppResult<Self> {
        let data_dir = paths
            .root
            .parent()
            .ok_or_else(|| AppError::config("logs directory has no parent"))?;
        private_fs::create_dir_all(data_dir)
            .and_then(|_| private_fs::create_dir_all(&paths.root))
            .map_err(|error| AppError::io("create the logs directory", error))?;
        let lock_path = paths.root.join(LOG_LOCK_FILE_NAME);
        let rotation_lock = open_log_file(&lock_path, false)
            .map_err(|error| AppError::io("open the log rotation lock", error))?;
        let logger = Self {
            level,
            paths,
            rotation_lock: Mutex::new(rotation_lock),
        };
        logger.with_lock(|| {
            open_log_file(&logger.paths.operations_log_file, true)?;
            open_log_file(&logger.paths.audit_log_file, true)?;
            Ok(())
        })?;
        Ok(logger)
    }

    pub fn level(&self) -> LogLevel {
        self.level
    }

    pub fn paths(&self) -> &LogPaths {
        &self.paths
    }

    pub fn write_operation(
        &self,
        level: LogLevel,
        target: &str,
        message: &str,
        fields: Value,
    ) -> AppResult<()> {
        if !self.level.allows(level) {
            return Ok(());
        }

        let mut record = base_record("operations");
        record.insert(
            "level".to_string(),
            Value::String(level.as_str().to_string()),
        );
        record.insert("target".to_string(), Value::String(target.to_string()));
        record.insert("message".to_string(), Value::String(message.to_string()));
        merge_fields(&mut record, fields);
        self.write_record(&self.paths.operations_log_file, Value::Object(record))
    }

    pub fn write_audit(&self, event: &str, fields: Value) -> AppResult<()> {
        let mut record = base_record("audit");
        record.insert("event".to_string(), Value::String(event.to_string()));
        record.insert(
            "surface".to_string(),
            Value::String(current_transport_surface().to_string()),
        );
        merge_fields(&mut record, fields);
        self.write_record(&self.paths.audit_log_file, Value::Object(record))
    }

    fn write_record(&self, path: &Path, record: Value) -> AppResult<()> {
        let sanitized = sanitize_value(record);
        let mut serialized = serde_json::to_string(&sanitized)
            .map_err(|error| AppError::config(format!("serialize log entry: {error}")))?;
        serialized.push('\n');

        self.with_lock(|| {
            rotate_if_needed(path)?;
            open_log_file(path, true)?.write_all(serialized.as_bytes())
        })?;
        eprint!("{serialized}");
        Ok(())
    }

    fn with_lock(&self, operation: impl FnOnce() -> io::Result<()>) -> AppResult<()> {
        let file = self
            .rotation_lock
            .lock()
            .map_err(|_| AppError::config("log writer mutex was poisoned"))?;
        file.lock()
            .map_err(|error| AppError::io("lock log files", error))?;
        let result = operation();
        let unlock = file.unlock();
        result
            .and(unlock)
            .map_err(|error| AppError::io("write log files", error))
    }
}

pub fn init_global_logger(data_dir: &Path, level: LogLevel) -> AppResult<()> {
    let logger = AppLogger::new(LogPaths::from_data_dir(data_dir), level)?;

    match GLOBAL_LOGGER.set(logger) {
        Ok(()) => Ok(()),
        Err(_) => Ok(()),
    }
}

pub fn global_log_paths(data_dir: &Path) -> LogPaths {
    LogPaths::from_data_dir(data_dir)
}

pub fn global_log_level() -> Option<LogLevel> {
    GLOBAL_LOGGER.get().map(AppLogger::level)
}

pub fn read_recent_issues(log_file: &Path, limit: usize) -> AppResult<Vec<RecentIssue>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let file = || -> io::Result<File> {
        let parent = log_file
            .parent()
            .ok_or_else(|| io::Error::other("log file has no parent"))?;
        if !fs::symlink_metadata(parent)?.is_dir() {
            return Err(io::Error::other("logs directory is not a real directory"));
        }
        private_fs::ensure_file(log_file)?;
        let file = private_fs::open_options().read(true).open(log_file)?;
        private_fs::check_file_handle(&file)?;
        Ok(file)
    };
    let mut file = match file() {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(AppError::io("open recent operations log", error)),
    };
    let mut contents = String::new();
    file.read_to_string(&mut contents)
        .map_err(|error| AppError::io("read recent operations log", error))?;

    let mut issues = Vec::new();
    for line in contents.lines().rev() {
        if issues.len() >= limit {
            break;
        }

        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };

        if let Some(issue) = recent_issue_from_value(&sanitize_value(value)) {
            issues.push(issue);
        }
    }

    Ok(issues)
}

pub fn log_operation(level: LogLevel, target: &str, message: &str, fields: Value) {
    if let Some(logger) = GLOBAL_LOGGER.get() {
        let _ = logger.write_operation(level, target, message, fields);
    }
}

pub fn log_audit(event: &str, fields: Value) {
    if let Some(logger) = GLOBAL_LOGGER.get() {
        let _ = logger.write_audit(event, fields);
    }
}

pub fn next_request_id(prefix: &str) -> String {
    let counter = REQUEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{counter}", timestamp_unix_ms())
}

pub async fn with_transport_surface<T, Fut>(surface: &'static str, future: Fut) -> T
where
    Fut: Future<Output = T>,
{
    TRANSPORT_SURFACE.scope(surface, future).await
}

pub fn current_transport_surface() -> &'static str {
    TRANSPORT_SURFACE
        .try_with(|surface| *surface)
        .unwrap_or("system")
}

fn open_log_file(path: &Path, append: bool) -> io::Result<File> {
    log_metadata(path)?;
    let mut options = private_fs::open_options();
    options.create(true);
    if append {
        options.append(true);
    } else {
        options.read(true).write(true);
    }
    let file = options.open(path)?;
    private_fs::check_file_handle(&file)?;
    Ok(file)
}

fn log_metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            private_fs::ensure_file(path)?;
            Ok(Some(metadata))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn rotate_if_needed(path: &Path) -> io::Result<()> {
    let Some(metadata) = log_metadata(path)? else {
        return Ok(());
    };
    if metadata.len() < ROTATE_AFTER_BYTES {
        return Ok(());
    }

    let rotations: Vec<_> = (1..=ROTATED_FILE_COUNT)
        .map(|index| {
            let path = rotated_path(path, index);
            let exists = log_metadata(&path)?.is_some();
            Ok((path, exists))
        })
        .collect::<io::Result<_>>()?;

    if let Some((oldest, true)) = rotations.last() {
        fs::remove_file(oldest)?;
    }

    for ((source, exists), (destination, _)) in rotations.iter().zip(rotations.iter().skip(1)).rev()
    {
        if *exists {
            fs::rename(source, destination)?;
        }
    }

    fs::rename(path, &rotations[0].0)
}

fn rotated_path(path: &Path, index: usize) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".{index}"));
    PathBuf::from(name)
}

fn base_record(stream: &str) -> Map<String, Value> {
    let mut record = Map::new();
    record.insert(
        "timestamp_unix_ms".to_string(),
        Value::Number(timestamp_unix_ms().into()),
    );
    record.insert("stream".to_string(), Value::String(stream.to_string()));
    record.insert(
        "surface".to_string(),
        Value::String(current_transport_surface().to_string()),
    );
    record
}

fn merge_fields(record: &mut Map<String, Value>, fields: Value) {
    match fields {
        Value::Object(map) => {
            for (key, value) in map {
                record.insert(key, value);
            }
        }
        Value::Null => {}
        other => {
            record.insert("details".to_string(), other);
        }
    }
}

fn sanitize_value(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut sanitized = Map::new();
            for (key, value) in map {
                if is_sensitive_key(&key) {
                    sanitized.insert(key, Value::String(REDACTED.to_string()));
                } else {
                    sanitized.insert(key, sanitize_value(value));
                }
            }
            Value::Object(sanitized)
        }
        Value::Array(values) => Value::Array(values.into_iter().map(sanitize_value).collect()),
        Value::String(value) if has_inline_secret(&value) => Value::String(REDACTED.to_string()),
        other => other,
    }
}

fn recent_issue_from_value(value: &Value) -> Option<RecentIssue> {
    let stored_level = value.get("level")?.as_str()?;
    let status = value.get("status").and_then(Value::as_u64);
    let success = value.get("success").and_then(Value::as_bool);
    let is_issue = matches!(stored_level, "warn" | "error")
        || status.is_some_and(|status| status >= 400)
        || success == Some(false);

    if !is_issue {
        return None;
    }

    let level = if matches!(stored_level, "warn" | "error") {
        stored_level.to_string()
    } else if status.is_some_and(|status| status >= 400) || success == Some(false) {
        "warn".to_string()
    } else {
        stored_level.to_string()
    };

    let timestamp_unix_ms = value.get("timestamp_unix_ms")?.as_u64()?;
    let surface = value
        .get("surface")
        .and_then(Value::as_str)
        .unwrap_or("system")
        .to_string();
    let target = value
        .get("target")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let request_id = value
        .get("request_id")
        .and_then(Value::as_str)
        .map(str::to_string);

    let summary = if let Some(path) = value.get("path").and_then(Value::as_str) {
        let status_code = status.unwrap_or(0);
        let failure_marker = value
            .get("error_code")
            .and_then(Value::as_str)
            .or_else(|| value.get("error_message").and_then(Value::as_str))
            .map(str::to_string)
            .unwrap_or_else(|| format!("HTTP {status_code}"));
        format!(
            "{} {} -> {} {}",
            value
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or("REQUEST"),
            path,
            status_code,
            failure_marker
        )
    } else if let Some(tool) = value.get("tool").and_then(Value::as_str) {
        let failure_marker = value
            .get("error_code")
            .and_then(Value::as_str)
            .or_else(|| value.get("error_message").and_then(Value::as_str))
            .unwrap_or("tool-failed");
        format!("{} -> {}", tool, failure_marker)
    } else {
        value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("recent issue")
            .to_string()
    };

    Some(RecentIssue {
        timestamp_unix_ms,
        level,
        surface,
        target,
        summary,
        request_id,
    })
}

fn is_sensitive_key(key: &str) -> bool {
    let normalized: String = key
        .bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|byte| byte.to_ascii_lowercase() as char)
        .collect();
    matches!(
        normalized.as_str(),
        "token" | "secret" | "cookie" | "setcookie" | "authorization" | "csrf"
    ) || [
        "apikey",
        "password",
        "passphrase",
        "credential",
        "credentialdigest",
        "privatekey",
        "privatekeypem",
        "pairingcode",
        "pairingcodesha256",
        "sessiontoken",
        "sessiontokensha256",
        "certificatepem",
        "csrftoken",
        "accesstoken",
        "refreshtoken",
        "browsertoken",
        "signaturederhex",
        "proxyauthorization",
        "apitoken",
    ]
    .iter()
    .any(|suffix| normalized.ends_with(suffix))
}

fn has_inline_secret(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let has_assignment = lower.match_indices([':', '=']).any(|(index, _)| {
        let prefix = lower[..index].trim_end().trim_end_matches(['"', '\'']);
        let key = prefix
            .rsplit(|character: char| {
                !character.is_ascii_alphanumeric() && !matches!(character, '_' | '-')
            })
            .next()
            .unwrap_or_default();
        is_sensitive_key(key)
    });
    let has_pem = lower.lines().any(|line| {
        let line = line.trim_start();
        line.starts_with("-----begin ")
            && (line.contains("private key-----") || line.contains("certificate-----"))
    });
    let mut previous_is_bearer = false;
    has_assignment
        || has_pem
        || lower.split_ascii_whitespace().any(|word| {
            let word = word.trim_matches(|character: char| !character.is_ascii_alphanumeric());
            let matches = previous_is_bearer && word.len() >= 32;
            previous_is_bearer = word == "bearer";
            matches
        })
}

fn timestamp_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_root() -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "mwh-logging-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&root).expect("create test root");
        root
    }

    #[test]
    fn parses_log_levels_case_insensitively() {
        assert_eq!(LogLevel::parse("DEBUG").expect("parse"), LogLevel::Debug);
        assert_eq!(LogLevel::parse("warn").expect("parse"), LogLevel::Warn);
        assert!(LogLevel::parse("verbose").is_err());
    }

    #[test]
    fn writes_redacted_operation_and_audit_logs() {
        let root = test_root();
        let logger =
            AppLogger::new(LogPaths::from_data_dir(&root), LogLevel::Debug).expect("create logger");

        logger
            .write_operation(
                LogLevel::Info,
                "test.operation",
                "operation log",
                json!({
                    "session_token": "secret",
                    "path": "/api/v1/items"
                }),
            )
            .expect("write operation");
        logger
            .write_audit(
                "item.create",
                json!({
                    "item_id": "item-1",
                    "pairing_code": "ABC123"
                }),
            )
            .expect("write audit");

        let operations =
            fs::read_to_string(&logger.paths.operations_log_file).expect("read operations log");
        let audit = fs::read_to_string(&logger.paths.audit_log_file).expect("read audit log");

        assert!(operations.contains("\"target\":\"test.operation\""));
        assert!(operations.contains("\"session_token\":\"[REDACTED]\""));
        assert!(audit.contains("\"event\":\"item.create\""));
        assert!(audit.contains("\"pairing_code\":\"[REDACTED]\""));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn logging_redacts_nested_fields_headers_and_encoded_key_material() {
        let fixture = json!({
            "details": [
                {"Authorization": "authorization-fixture"},
                {"Set-Cookie": "cookie-fixture"},
                {"csrfToken": "csrf-fixture"},
                {"operatorCredentialDigest": "digest-fixture"},
                {"tls_private_key_pem": "key-fixture"},
                "wrapper\n-----BEGIN PRIVATE KEY-----\nkey-value-fixture",
                "Authorization: Basic header-value-fixture",
                "Bearer aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                {"pairing-code-sha256": "pairing-digest-fixture"},
                {"accessToken": "access-token-fixture"},
                "malformed fixture session_token=inline-fixture",
                {"request_id": "http-42", "certificate_fingerprint_sha256": "fixture"}
            ]
        });
        let sanitized = sanitize_value(fixture);
        for member in sanitized["details"].as_array().unwrap().iter().take(11) {
            let value = match member {
                Value::Object(object) => object.values().next().unwrap(),
                other => other,
            };
            assert_eq!(value, REDACTED);
        }
        let visible = &sanitized["details"][11];
        assert_eq!(visible["request_id"], "http-42");
        assert_eq!(visible["certificate_fingerprint_sha256"], "fixture");
    }

    #[cfg(unix)]
    #[test]
    fn logging_rotation_is_private_for_existing_writers() {
        use std::os::unix::fs::PermissionsExt;

        let root = test_root();
        let paths = LogPaths::from_data_dir(&root);
        let first = AppLogger::new(paths.clone(), LogLevel::Info).unwrap();
        let second = AppLogger::new(paths.clone(), LogLevel::Info).unwrap();
        open_log_file(&paths.operations_log_file, true)
            .unwrap()
            .set_len(ROTATE_AFTER_BYTES)
            .unwrap();
        std::thread::scope(|scope| {
            for index in 0..12 {
                let logger = if index % 2 == 0 { &first } else { &second };
                scope.spawn(move || {
                    logger
                        .write_operation(
                            LogLevel::Info,
                            "test.rotate",
                            "append",
                            json!({
                                "fixture_index": index
                            }),
                        )
                        .unwrap();
                });
            }
        });
        let rotation = rotated_path(&paths.operations_log_file, 1);
        assert_eq!(fs::metadata(&rotation).unwrap().len(), ROTATE_AFTER_BYTES);
        assert_eq!(
            fs::metadata(&paths.root).unwrap().permissions().mode() & 0o777,
            0o700
        );
        for path in [
            rotation,
            paths.operations_log_file.clone(),
            paths.audit_log_file,
            paths.root.join(LOG_LOCK_FILE_NAME),
        ] {
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let mut indices: Vec<_> = fs::read_to_string(&paths.operations_log_file)
            .unwrap()
            .lines()
            .map(|line| {
                serde_json::from_str::<Value>(line).unwrap()["fixture_index"]
                    .as_u64()
                    .unwrap()
            })
            .collect();
        indices.sort_unstable();
        assert_eq!(indices, (0..12).collect::<Vec<_>>());
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn logging_refuses_to_rotate_through_a_link() {
        use std::os::unix::fs::symlink;

        let root = test_root();
        let paths = LogPaths::from_data_dir(&root);
        let logger = AppLogger::new(paths.clone(), LogLevel::Info).unwrap();
        let other = root.join("unrelated-fixture");
        private_fs::write_new(&other, b"unchanged synthetic content").unwrap();
        let rotation = rotated_path(&paths.operations_log_file, 1);
        symlink(&other, &rotation).unwrap();
        open_log_file(&paths.operations_log_file, true)
            .unwrap()
            .set_len(ROTATE_AFTER_BYTES)
            .unwrap();
        assert!(
            logger
                .write_operation(LogLevel::Info, "test.rotate", "append", Value::Null)
                .is_err()
        );
        assert_eq!(
            fs::read_to_string(other).unwrap(),
            "unchanged synthetic content"
        );
        assert_eq!(
            fs::metadata(&paths.operations_log_file).unwrap().len(),
            ROTATE_AFTER_BYTES
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_recent_warn_and_failed_request_issues() {
        let root = test_root();
        let paths = LogPaths::from_data_dir(&root);
        private_fs::create_dir_all(&paths.root).expect("create logs root");
        private_fs::write_new(
            &paths.operations_log_file,
            concat!(
                "{\"timestamp_unix_ms\":1,\"stream\":\"operations\",\"surface\":\"api\",\"level\":\"info\",\"target\":\"http.request\",\"message\":\"HTTP request completed\",\"path\":\"/api/v1/items\",\"status\":200}\n",
                "{\"timestamp_unix_ms\":2,\"stream\":\"operations\",\"surface\":\"api\",\"level\":\"warn\",\"target\":\"http.request\",\"message\":\"HTTP request completed\",\"request_id\":\"http-2\",\"method\":\"POST\",\"path\":\"/api/v1/items/analyze-photo\",\"status\":400,\"error_code\":\"NO_IMAGE_FILE\"}\n",
                "{\"timestamp_unix_ms\":3,\"stream\":\"operations\",\"surface\":\"mcp\",\"level\":\"info\",\"target\":\"mcp.tool\",\"message\":\"Handled MCP tool call\",\"tool\":\"wardrobe.delete_item\",\"success\":false}\n"
            )
            .as_bytes(),
        )
        .expect("write operations log");

        let issues =
            read_recent_issues(&paths.operations_log_file, 10).expect("read recent issues");

        assert_eq!(issues.len(), 2);
        assert_eq!(issues[0].timestamp_unix_ms, 3);
        assert!(issues[0].summary.contains("wardrobe.delete_item"));
        assert_eq!(issues[1].request_id.as_deref(), Some("http-2"));

        let _ = fs::remove_dir_all(&root);
    }
}
