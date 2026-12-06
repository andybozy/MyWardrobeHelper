use std::fmt::{Display, Formatter};
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sqlx::Error as SqlxError;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaError {
    InvalidMultipart,
    InvalidFileCount,
    TooLarge,
    UnsupportedType,
}

impl MediaError {
    fn public_message(self) -> (&'static str, &'static str) {
        match self {
            Self::InvalidMultipart => (
                "INVALID_MULTIPART",
                "The multipart upload could not be read.",
            ),
            Self::InvalidFileCount => (
                "INVALID_FILE_COUNT",
                "The number of files is outside the allowed range.",
            ),
            Self::TooLarge => ("MEDIA_TOO_LARGE", "The upload exceeds the size limit."),
            Self::UnsupportedType => (
                "UNSUPPORTED_MEDIA_TYPE",
                "The file content or declared media type is unsupported.",
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityError {
    SessionRequired,
    SessionExpired,
    SessionClosed,
    DeviceRevoked,
    RepairRequired,
    SessionProofInvalid,
    Forbidden,
}

impl SecurityError {
    fn public_message(self) -> (&'static str, &'static str) {
        match self {
            Self::SessionRequired => ("SESSION_REQUIRED", "A trusted device session is required."),
            Self::SessionExpired => ("SESSION_EXPIRED", "The trusted device session has expired."),
            Self::SessionClosed => ("SESSION_CLOSED", "The trusted device session has closed."),
            Self::DeviceRevoked => ("DEVICE_REVOKED", "The trusted device has been revoked."),
            Self::RepairRequired => (
                "REPAIR_REQUIRED",
                "Enroll the device again using the current client.",
            ),
            Self::SessionProofInvalid => (
                "SESSION_PROOF_INVALID",
                "The device challenge or proof is invalid.",
            ),
            Self::Forbidden => ("FORBIDDEN", "The caller lacks the required scope."),
        }
    }
}

#[derive(Debug)]
pub enum AppError {
    InvalidArgument(String),
    PairingInvalid,
    Security(SecurityError),
    Media(MediaError),
    InvalidField {
        field: String,
        message: String,
    },
    NotFound {
        code: &'static str,
        message: &'static str,
    },
    Conflict {
        message: &'static str,
    },
    UseMoveEndpoint,
    Config(String),
    Io {
        context: String,
        source: io::Error,
    },
    Database {
        context: String,
        source: SqlxError,
    },
    NotInitialized {
        data_dir: PathBuf,
        reason: String,
    },
}

pub(crate) const ITEM_MISSING: AppError = AppError::NotFound {
    code: "ITEM_NOT_FOUND",
    message: "Item not found",
};
pub(crate) const LOCATION_MISSING: AppError = AppError::NotFound {
    code: "LOCATION_NOT_FOUND",
    message: "Location not found",
};
pub(crate) const TRIP_MISSING: AppError = AppError::NotFound {
    code: "TRIP_NOT_FOUND",
    message: "Trip not found",
};
pub(crate) const TRIP_ITEM_MISSING: AppError = AppError::NotFound {
    code: "TRIP_ITEM_NOT_FOUND",
    message: "The trip item does not exist in this trip.",
};
pub(crate) const TAG_MISSING: AppError = AppError::NotFound {
    code: "TAG_NOT_FOUND",
    message: "Physical tag not found",
};
pub(crate) const MEDIA_MISSING: AppError = AppError::NotFound {
    code: "ITEM_MEDIA_NOT_FOUND",
    message: "Item media not found",
};

impl From<SecurityError> for AppError {
    fn from(error: SecurityError) -> Self {
        Self::Security(error)
    }
}

impl From<MediaError> for AppError {
    fn from(error: MediaError) -> Self {
        Self::Media(error)
    }
}

impl AppError {
    pub fn invalid_field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::InvalidField {
            field: field.into(),
            message: message.into(),
        }
    }

    pub(crate) fn public_parts(self) -> (&'static str, String, Option<Value>) {
        match self {
            Self::InvalidField { field, message } => {
                ("INVALID_REQUEST", message, Some(json!({ "field": field })))
            }
            Self::InvalidArgument(message) => ("INVALID_REQUEST", message, None),
            Self::NotFound { code, message } => (code, message.into(), None),
            Self::Conflict { message } => ("CONFLICT", message.into(), None),
            Self::UseMoveEndpoint => (
                "USE_MOVE_ENDPOINT",
                "Use the move operation to change the current location.".into(),
                Some(json!({ "field": "current_location_id" })),
            ),
            Self::PairingInvalid => (
                "PAIRING_INVALID",
                "The pairing code is invalid, expired or already used.".into(),
                None,
            ),
            Self::Security(error) => {
                let (code, message) = error.public_message();
                (code, message.into(), None)
            }
            Self::Media(error) => {
                let (code, message) = error.public_message();
                (code, message.into(), None)
            }
            Self::NotInitialized { .. } => (
                "SERVICE_NOT_READY",
                "The local wardrobe backend is not initialized yet.".into(),
                None,
            ),
            Self::Config(_) | Self::Io { .. } | Self::Database { .. } => {
                ("INTERNAL_ERROR", "Internal server error".into(), None)
            }
        }
    }

    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::InvalidArgument(message.into())
    }

    pub fn config(message: impl Into<String>) -> Self {
        Self::Config(message.into())
    }

    pub fn io(context: impl Into<String>, source: io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }

    pub fn database(context: impl Into<String>, source: SqlxError) -> Self {
        Self::Database {
            context: context.into(),
            source,
        }
    }

    pub fn not_initialized(data_dir: impl Into<PathBuf>, reason: impl Into<String>) -> Self {
        Self::NotInitialized {
            data_dir: data_dir.into(),
            reason: reason.into(),
        }
    }
}

pub fn io_error(context: impl Into<String>) -> impl FnOnce(io::Error) -> AppError {
    move |source| AppError::io(context.into(), source)
}

pub fn io_error_path(action: &str, path: &Path) -> impl FnOnce(io::Error) -> AppError {
    let context = format!("{action} {}", path.display());
    move |source| AppError::io(context, source)
}

impl Display for AppError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidArgument(message) | Self::InvalidField { message, .. } => {
                write!(f, "invalid argument: {message}")
            }
            Self::PairingInvalid => write!(f, "invalid, expired or used pairing code"),
            Self::Security(error) => f.write_str(error.public_message().1),
            Self::Media(error) => f.write_str(error.public_message().1),
            Self::NotFound { message, .. } | Self::Conflict { message } => f.write_str(message),
            Self::UseMoveEndpoint => {
                f.write_str("Use the move operation to change the current location.")
            }
            Self::Config(message) => write!(f, "configuration error: {message}"),
            Self::Io { context, source } => write!(f, "{context}: {source}"),
            Self::Database { context, source } => write!(f, "{context}: {source}"),
            Self::NotInitialized { data_dir, reason } => {
                write!(
                    f,
                    "data directory {} is not initialized: {reason}",
                    data_dir.display()
                )
            }
        }
    }
}

impl std::error::Error for AppError {}
