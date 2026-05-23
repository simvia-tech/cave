//! Local registry of submitted Qarnot jobs.
//!
//! Each successful submission records a [`JobInfo`] entry in
//! `~/.cave_qarnot_jobs.json` so users can list past submissions
//! without re-querying the API. The registry is best-effort: a missing or
//! corrupted file is handled gracefully.

use crate::qarnot::error::QarnotError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Filename of the registry inside the user home directory.
pub const REGISTRY_FILENAME: &str = ".cave_qarnot_jobs.json";

/// One entry per submission.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobInfo {
    pub uuid: String,
    pub name: String,
    pub submitted_at: DateTime<Utc>,
    pub export_file: String,
    pub bucket_name: String,
    pub status: String,
}

/// Top-level container persisted as JSON.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JobRegistry {
    #[serde(default)]
    pub jobs: Vec<JobInfo>,
}

impl JobRegistry {
    /// Build the registry path (`~/.cave_qarnot_jobs.json`).
    pub fn path() -> Result<PathBuf, QarnotError> {
        dirs::home_dir()
            .map(|h| h.join(REGISTRY_FILENAME))
            .ok_or_else(|| QarnotError::ConfigError("Home directory not found".to_string()))
    }

    /// Load the registry from disk, returning an empty one when the file
    /// doesn't exist or is unreadable.
    pub fn load() -> Result<Self, QarnotError> {
        let path = Self::path()?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(&path).map_err(|e| {
            QarnotError::ConfigError(format!("Cannot read registry {}: {}", path.display(), e))
        })?;
        // Be tolerant: a corrupted registry shouldn't abort the operation.
        Ok(serde_json::from_str(&content).unwrap_or_default())
    }

    /// Persist the registry on disk.
    pub fn save(&self) -> Result<(), QarnotError> {
        let path = Self::path()?;
        let content = serde_json::to_string_pretty(self)?;
        std::fs::write(&path, content).map_err(|e| {
            QarnotError::ConfigError(format!("Cannot write registry {}: {}", path.display(), e))
        })?;
        Ok(())
    }

    /// Append a new [`JobInfo`] and immediately save.
    pub fn add(&mut self, job: JobInfo) -> Result<(), QarnotError> {
        self.jobs.push(job);
        self.save()
    }

    /// Update the cached `status` of a previously registered job.
    /// A no-op when the UUID is unknown.
    pub fn update_status(&mut self, uuid: &str, status: String) -> Result<(), QarnotError> {
        let mut updated = false;
        for job in self.jobs.iter_mut() {
            if job.uuid == uuid {
                job.status = status.clone();
                updated = true;
            }
        }
        if updated {
            self.save()?;
        }
        Ok(())
    }

    /// Remove a job from the registry.
    pub fn remove(&mut self, uuid: &str) -> Result<(), QarnotError> {
        let before = self.jobs.len();
        self.jobs.retain(|j| j.uuid != uuid);
        if self.jobs.len() != before {
            self.save()?;
        }
        Ok(())
    }

    /// Look up a job by UUID.
    pub fn get(&self, uuid: &str) -> Option<&JobInfo> {
        self.jobs.iter().find(|j| j.uuid == uuid)
    }
}
