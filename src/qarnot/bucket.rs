//! S3-compatible bucket operations against Qarnot's storage backend.
//!
//! Qarnot exposes its object storage through an S3-compatible endpoint that
//! uses the user email as the access key and the API token as the secret key.
//! This module wraps `aws-sdk-s3` with a small synchronous facade so the rest
//! of cave doesn't have to deal with `async`/`tokio` runtimes.

use crate::qarnot::error::QarnotError;
use aws_sdk_s3::config::{Credentials, Region};
use aws_sdk_s3::primitives::ByteStream;
use aws_sdk_s3::Client as S3Client;
use std::path::{Path, PathBuf};
use tokio::runtime::Runtime;

/// Build an S3 client targeting the Qarnot storage endpoint.
///
/// # Arguments
/// * `endpoint_url` - URL returned by `GET /settings` (or the user-supplied one).
/// * `email`        - Qarnot account email; used as `aws_access_key_id`.
/// * `api_token`    - Qarnot API token; used as `aws_secret_access_key`.
pub fn build_s3_client(endpoint_url: &str, email: &str, api_token: &str) -> S3Client {
    let credentials = Credentials::new(email, api_token, None, None, "qarnot");
    let cfg = aws_sdk_s3::Config::builder()
        .behavior_version(aws_sdk_s3::config::BehaviorVersion::latest())
        .endpoint_url(endpoint_url)
        .region(Region::new("qarnot"))
        .credentials_provider(credentials)
        .force_path_style(true)
        .build();
    S3Client::from_conf(cfg)
}

/// Synchronous wrapper around an [`S3Client`] dedicated to one bucket.
pub struct Bucket {
    pub name: String,
    client: S3Client,
    runtime: Runtime,
}

impl Bucket {
    /// Build a new [`Bucket`] handle. This does *not* create the bucket on the
    /// remote side.
    pub fn new(name: String, client: S3Client) -> Result<Self, QarnotError> {
        let runtime = Runtime::new().map_err(|e| {
            QarnotError::S3Error(format!("Failed to start tokio runtime: {}", e))
        })?;
        Ok(Self {
            name,
            client,
            runtime,
        })
    }

    /// Create the bucket on the remote side. Idempotent: if the bucket already
    /// exists for this user, the call silently succeeds.
    pub fn create(&self) -> Result<(), QarnotError> {
        let client = self.client.clone();
        let name = self.name.clone();
        self.runtime.block_on(async move {
            match client.create_bucket().bucket(&name).send().await {
                Ok(_) => Ok(()),
                Err(err) => {
                    let msg = err.to_string();
                    // Both AWS S3 and most S3-compatible backends return
                    // either `BucketAlreadyOwnedByYou` or `BucketAlreadyExists`
                    // when the bucket is already present.
                    if msg.contains("BucketAlreadyOwnedByYou")
                        || msg.contains("BucketAlreadyExists")
                    {
                        Ok(())
                    } else {
                        Err(QarnotError::BucketError(format!(
                            "Failed to create bucket '{}': {}",
                            name, msg
                        )))
                    }
                }
            }
        })
    }

    /// Upload a single local file at the bucket root. The remote key is the
    /// file's basename.
    pub fn upload_file(&self, local_path: &Path) -> Result<(), QarnotError> {
        let key = local_path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| {
                QarnotError::S3Error(format!(
                    "Invalid file name: {}",
                    local_path.display()
                ))
            })?
            .to_string();
        let bucket = self.name.clone();
        let client = self.client.clone();
        let path = local_path.to_path_buf();

        self.runtime.block_on(async move {
            let body = ByteStream::from_path(&path).await.map_err(|e| {
                QarnotError::S3Error(format!(
                    "Cannot read '{}': {}",
                    path.display(),
                    e
                ))
            })?;
            client
                .put_object()
                .bucket(&bucket)
                .key(&key)
                .body(body)
                .send()
                .await
                .map_err(|e| {
                    QarnotError::S3Error(format!(
                        "Upload of '{}' to bucket '{}' failed: {}",
                        path.display(),
                        bucket,
                        e
                    ))
                })?;
            Ok::<(), QarnotError>(())
        })
    }

    /// Upload several files at the bucket root, printing a progress line per
    /// file.
    pub fn upload_files(&self, files: &[PathBuf]) -> Result<(), QarnotError> {
        for (idx, file) in files.iter().enumerate() {
            println!(
                "  [{}/{}] {}",
                idx + 1,
                files.len(),
                file.display()
            );
            self.upload_file(file)?;
        }
        Ok(())
    }

    /// List every object key in the bucket.
    pub fn list_keys(&self) -> Result<Vec<String>, QarnotError> {
        let bucket = self.name.clone();
        let client = self.client.clone();

        self.runtime.block_on(async move {
            let mut keys: Vec<String> = Vec::new();
            let mut continuation: Option<String> = None;
            loop {
                let mut req = client.list_objects_v2().bucket(&bucket);
                if let Some(token) = &continuation {
                    req = req.continuation_token(token);
                }
                let resp = req.send().await.map_err(|e| {
                    QarnotError::S3Error(format!(
                        "ListObjectsV2 on '{}' failed: {}",
                        bucket, e
                    ))
                })?;
                if let Some(contents) = resp.contents {
                    for obj in contents {
                        if let Some(k) = obj.key {
                            keys.push(k);
                        }
                    }
                }
                let truncated = resp.is_truncated.unwrap_or(false);
                if !truncated {
                    break;
                }
                continuation = resp.next_continuation_token;
            }
            Ok::<Vec<String>, QarnotError>(keys)
        })
    }

    /// Download every object in the bucket into `output_dir`. Subdirectories
    /// in object keys (`/`-separated) are created on the fly.
    pub fn download_all(&self, output_dir: &Path) -> Result<usize, QarnotError> {
        if !output_dir.exists() {
            std::fs::create_dir_all(output_dir).map_err(|e| {
                QarnotError::S3Error(format!(
                    "Cannot create output dir {}: {}",
                    output_dir.display(),
                    e
                ))
            })?;
        }

        let keys = self.list_keys()?;
        let bucket = self.name.clone();
        let client = self.client.clone();
        let out = output_dir.to_path_buf();
        let total = keys.len();

        self.runtime.block_on(async move {
            for (idx, key) in keys.iter().enumerate() {
                println!("  [{}/{}] {}", idx + 1, total, key);
                let resp = client
                    .get_object()
                    .bucket(&bucket)
                    .key(key)
                    .send()
                    .await
                    .map_err(|e| {
                        QarnotError::S3Error(format!(
                            "GetObject '{}' from '{}' failed: {}",
                            key, bucket, e
                        ))
                    })?;
                let local_path = out.join(key);
                if let Some(parent) = local_path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        QarnotError::S3Error(format!(
                            "Cannot create dir {}: {}",
                            parent.display(),
                            e
                        ))
                    })?;
                }
                let bytes = resp.body.collect().await.map_err(|e| {
                    QarnotError::S3Error(format!("Read body of '{}': {}", key, e))
                })?;
                std::fs::write(&local_path, bytes.into_bytes()).map_err(|e| {
                    QarnotError::S3Error(format!(
                        "Write {}: {}",
                        local_path.display(),
                        e
                    ))
                })?;
            }
            Ok::<usize, QarnotError>(total)
        })
    }
}
