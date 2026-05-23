//! Errors for the Qarnot integration.
//!
//! Provides a dedicated [`QarnotError`] enum for everything related to the
//! Qarnot API and S3-compatible storage operations. The errors are convertible
//! to the global [`crate::manage::CaveError`] used by the CLI dispatcher.

use std::fmt;

/// Errors that can occur when interacting with the Qarnot API or its
/// S3-compatible storage backend.
#[derive(Debug)]
pub enum QarnotError {
    /// Low-level HTTP error from `reqwest`.
    HttpError(String),
    /// Qarnot API returned a non-success status code.
    ApiError { code: u16, message: String },
    /// Authentication failed (invalid token).
    Unauthorized(String),
    /// Insufficient credits on the Qarnot account.
    NotEnoughCredits(String),
    /// Task UUID was not found.
    TaskNotFound(String),
    /// Bucket-level error (creation, listing).
    BucketError(String),
    /// S3 transfer error (upload/download).
    S3Error(String),
    /// Configuration is missing or invalid.
    ConfigError(String),
    /// JSON serialization/deserialization error.
    SerializationError(String),
    /// I/O error while reading a local file.
    IoError(String),
}

impl fmt::Display for QarnotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QarnotError::HttpError(msg) => write!(f, "HTTP error: {}", msg),
            QarnotError::ApiError { code, message } => {
                write!(f, "Qarnot API error ({}): {}", code, message)
            }
            QarnotError::Unauthorized(msg) => {
                write!(f, "Qarnot authentication failed: {}", msg)
            }
            QarnotError::NotEnoughCredits(msg) => {
                write!(f, "Not enough credits on Qarnot account: {}", msg)
            }
            QarnotError::TaskNotFound(uuid) => {
                write!(f, "Qarnot task not found: {}", uuid)
            }
            QarnotError::BucketError(msg) => write!(f, "Qarnot bucket error: {}", msg),
            QarnotError::S3Error(msg) => write!(f, "Qarnot S3 storage error: {}", msg),
            QarnotError::ConfigError(msg) => {
                write!(f, "Qarnot configuration error: {}", msg)
            }
            QarnotError::SerializationError(msg) => {
                write!(f, "Qarnot JSON error: {}", msg)
            }
            QarnotError::IoError(msg) => write!(f, "I/O error: {}", msg),
        }
    }
}

impl std::error::Error for QarnotError {}

impl From<reqwest::Error> for QarnotError {
    fn from(err: reqwest::Error) -> Self {
        QarnotError::HttpError(err.to_string())
    }
}

impl From<serde_json::Error> for QarnotError {
    fn from(err: serde_json::Error) -> Self {
        QarnotError::SerializationError(err.to_string())
    }
}

impl From<std::io::Error> for QarnotError {
    fn from(err: std::io::Error) -> Self {
        QarnotError::IoError(err.to_string())
    }
}
