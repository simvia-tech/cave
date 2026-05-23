//! HTTP client wrapping the Qarnot REST API.
//!
//! The client takes care of authentication (the API token is sent as the raw
//! `Authorization` header value, matching the behaviour of the official
//! Python SDK) and exposes a small set of synchronous methods around the
//! endpoints cave actually needs:
//!
//! - submit a task,
//! - retrieve a task status,
//! - read stdout/stderr,
//! - abort or delete a task.
//!
//! The S3 client used for bucket operations is built once at construction
//! time and re-used by [`crate::qarnot::bucket::Bucket`].

use crate::qarnot::bucket::{build_s3_client, Bucket};
use crate::qarnot::config::QarnotConfig;
use crate::qarnot::error::QarnotError;
use crate::qarnot::task::{TaskPayload, TaskStatus, TaskSubmitResponse};
use aws_sdk_s3::Client as S3Client;
use reqwest::blocking::{Client as HttpClient, Response};
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, USER_AGENT};
use std::time::Duration;

const CAVE_USER_AGENT: &str = concat!("cave/", env!("CARGO_PKG_VERSION"));
const HTTP_TIMEOUT_SECS: u64 = 60;

/// High-level Qarnot client used by every cave subcommand.
pub struct QarnotClient {
    http: HttpClient,
    api_url: String,
    #[allow(dead_code)]
    api_token: String,
    s3_client: S3Client,
    #[allow(dead_code)]
    config: QarnotConfig,
}

impl QarnotClient {
    /// Build a [`QarnotClient`] from a resolved configuration.
    ///
    /// If `config.storage_url` is `None`, the storage URL is fetched once
    /// from `GET /settings`.
    pub fn new(mut config: QarnotConfig) -> Result<Self, QarnotError> {
        let mut headers = HeaderMap::new();
        let auth_value = HeaderValue::from_str(&config.api_token)
            .map_err(|e| QarnotError::ConfigError(format!("Invalid API token: {}", e)))?;
        headers.insert(AUTHORIZATION, auth_value);
        headers.insert(USER_AGENT, HeaderValue::from_static(CAVE_USER_AGENT));

        let http = HttpClient::builder()
            .default_headers(headers)
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .build()
            .map_err(|e| QarnotError::HttpError(format!("Cannot build HTTP client: {}", e)))?;

        // Resolve storage URL via /settings if not provided.
        if config.storage_url.is_none() {
            let url = format!("{}/settings", config.api_url.trim_end_matches('/'));
            let resp = http.get(&url).send()?;
            let status = resp.status();
            if !status.is_success() {
                return Err(QarnotError::ApiError {
                    code: status.as_u16(),
                    message: resp.text().unwrap_or_default(),
                });
            }
            let value: serde_json::Value = resp.json()?;
            let storage = value
                .get("storage")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| {
                    QarnotError::ConfigError(
                        "Qarnot /settings did not return a storage URL".to_string(),
                    )
                })?;
            config.storage_url = Some(storage);
        }

        let storage_url = config.storage_url.clone().unwrap();
        let s3_client = build_s3_client(&storage_url, &config.email, &config.api_token);

        Ok(Self {
            http,
            api_url: config.api_url.trim_end_matches('/').to_string(),
            api_token: config.api_token.clone(),
            s3_client,
            config,
        })
    }

    /// Resolved configuration used to build this client.
    #[allow(dead_code)]
    pub fn config(&self) -> &QarnotConfig {
        &self.config
    }

    /// Get a [`Bucket`] handle wrapping the embedded S3 client.
    pub fn bucket(&self, name: impl Into<String>) -> Result<Bucket, QarnotError> {
        Bucket::new(name.into(), self.s3_client.clone())
    }

    /// Build a full URL by appending `path` to the API base URL.
    fn url(&self, path: &str) -> String {
        format!("{}/{}", self.api_url, path.trim_start_matches('/'))
    }

    /// Translate a non-success [`Response`] into a [`QarnotError`] with the
    /// most informative message we can extract.
    fn check_status(resp: Response, context: &str) -> Result<Response, QarnotError> {
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        let code = status.as_u16();
        let body = resp.text().unwrap_or_default();
        let message = if body.is_empty() {
            context.to_string()
        } else {
            format!("{}: {}", context, body)
        };
        match code {
            401 => Err(QarnotError::Unauthorized(message)),
            402 => Err(QarnotError::NotEnoughCredits(message)),
            404 => Err(QarnotError::TaskNotFound(message)),
            _ => Err(QarnotError::ApiError { code, message }),
        }
    }

    /// Submit a task. Returns the UUID assigned by Qarnot.
    pub fn submit_task(&self, payload: &TaskPayload) -> Result<String, QarnotError> {
        let url = self.url("tasks");

        // Dump the serialized payload at debug level for troubleshooting.
        // Enable with `CAVE_DEBUG=true`.
        if log::log_enabled!(log::Level::Debug) {
            match serde_json::to_string_pretty(payload) {
                Ok(body) => log::debug!("POST {} payload:\n{}", url, body),
                Err(e) => log::debug!("Failed to pretty-print submit payload: {}", e),
            }
        }

        let resp = self.http.post(&url).json(payload).send()?;
        let resp = Self::check_status(resp, "submit_task")?;
        let parsed: TaskSubmitResponse = resp.json()?;
        Ok(parsed.uuid)
    }

    /// Get the current status for a given task UUID.
    pub fn get_task_status(&self, uuid: &str) -> Result<TaskStatus, QarnotError> {
        let url = self.url(&format!("tasks/{}", uuid));
        let resp = self.http.get(&url).send()?;
        let resp = Self::check_status(resp, "get_task_status")?;
        let parsed: TaskStatus = resp.json()?;
        Ok(parsed)
    }

    /// Read accumulated stdout for a task.
    pub fn get_stdout(&self, uuid: &str) -> Result<String, QarnotError> {
        let url = self.url(&format!("tasks/{}/stdout", uuid));
        let resp = self.http.get(&url).send()?;
        let resp = Self::check_status(resp, "get_stdout")?;
        Ok(resp.text()?)
    }

    /// Read accumulated stderr for a task.
    pub fn get_stderr(&self, uuid: &str) -> Result<String, QarnotError> {
        let url = self.url(&format!("tasks/{}/stderr", uuid));
        let resp = self.http.get(&url).send()?;
        let resp = Self::check_status(resp, "get_stderr")?;
        Ok(resp.text()?)
    }

    /// Abort a running task.
    pub fn abort_task(&self, uuid: &str) -> Result<(), QarnotError> {
        let url = self.url(&format!("tasks/{}/abort", uuid));
        let resp = self.http.post(&url).send()?;
        Self::check_status(resp, "abort_task")?;
        Ok(())
    }

    /// Delete a task. `purge` is forwarded as the `purgeBucket` query
    /// parameter, deleting the associated bucket as well.
    pub fn delete_task(&self, uuid: &str, purge: bool) -> Result<(), QarnotError> {
        let url = self.url(&format!(
            "tasks/{}?purgeData={}&purgeResources={}",
            uuid, purge, purge
        ));
        let resp = self.http.delete(&url).send()?;
        Self::check_status(resp, "delete_task")?;
        Ok(())
    }

    /// Reference to the underlying `aws_sdk_s3` client (mostly for advanced
    /// uses outside of [`Bucket`]).
    #[allow(dead_code)]
    pub fn s3_client(&self) -> &S3Client {
        &self.s3_client
    }

    /// Token used by this client (mostly for diagnostics).
    #[allow(dead_code)]
    pub fn api_token(&self) -> &str {
        &self.api_token
    }
}
