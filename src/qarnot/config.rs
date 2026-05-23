//! Qarnot configuration handling.
//!
//! The configuration is split between a mandatory **global** file
//! (`~/.qarnotconfig`) that contains the credentials and the user defaults,
//! and an **optional local** file (`./.qarnotconfig`) located in the current
//! working directory that can override any of the global fields.
//!
//! This allows users to set a sensible default once and tweak per-project
//! parameters (Docker tag, hardware, slot count) without retyping their
//! credentials.

use crate::qarnot::error::QarnotError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Default Qarnot API URL.
pub const DEFAULT_API_URL: &str = "https://api.qarnot.com";
/// Default Qarnot profile name for code_aster jobs.
pub const DEFAULT_PROFILE: &str = "code-aster";
/// Default Docker tag used for the code_aster image on Qarnot.
pub const DEFAULT_DOCKER_TAG: &str = "dev";
/// Default number of slots passed to the cluster setup.
pub const DEFAULT_SLOTS: &str = "8";
/// Default hardware constraint identifier.
pub const DEFAULT_HARDWARE: &str = "28c-128g-intel-dual-xeon2680v4-ssd";
/// Local config filename (in CWD).
pub const LOCAL_CONFIG_FILENAME: &str = ".qarnotconfig";
/// Global config filename (in $HOME).
pub const GLOBAL_CONFIG_FILENAME: &str = ".qarnotconfig";

/// Final, resolved configuration used when interacting with the Qarnot API.
///
/// All fields are mandatory at this point: the global file provides defaults
/// and the local file can override them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QarnotConfig {
    /// Qarnot API token (used for both REST API and S3 storage authentication).
    pub api_token: String,
    /// Account email (used as S3 access key id).
    pub email: String,
    /// Qarnot REST API URL.
    pub api_url: String,
    /// Optional pre-configured S3-compatible storage URL. If `None`, it will be
    /// fetched from the `/settings` endpoint at client creation time.
    #[serde(default)]
    pub storage_url: Option<String>,
    /// Profile to run on Qarnot (e.g. `code-aster`).
    pub profile: String,
    /// Docker tag for the code_aster image (constant `DOCKER_TAG`).
    pub docker_tag: String,
    /// Number of slots for the cluster setup (constant `SETUP_CLUSTER_NB_SLOTS`).
    pub setup_cluster_nb_slots: String,
    /// Number of instances to run (always 1 in v1).
    pub instance_count: u32,
    /// Specific hardware constraint string (e.g. `28c-128g-intel-dual-xeon2680v4-ssd`).
    pub hardware: String,
}

/// Partial configuration as it appears on disk. Every field is optional so a
/// local override file can leave most of them out.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PartialQarnotConfig {
    pub api_token: Option<String>,
    pub email: Option<String>,
    pub api_url: Option<String>,
    pub storage_url: Option<String>,
    pub profile: Option<String>,
    pub docker_tag: Option<String>,
    pub setup_cluster_nb_slots: Option<String>,
    pub instance_count: Option<u32>,
    pub hardware: Option<String>,
}

impl PartialQarnotConfig {
    /// Merge another partial config into this one. Values from `other` take
    /// precedence over values already present in `self`.
    pub fn merge(&mut self, other: PartialQarnotConfig) {
        if other.api_token.is_some() {
            self.api_token = other.api_token;
        }
        if other.email.is_some() {
            self.email = other.email;
        }
        if other.api_url.is_some() {
            self.api_url = other.api_url;
        }
        if other.storage_url.is_some() {
            self.storage_url = other.storage_url;
        }
        if other.profile.is_some() {
            self.profile = other.profile;
        }
        if other.docker_tag.is_some() {
            self.docker_tag = other.docker_tag;
        }
        if other.setup_cluster_nb_slots.is_some() {
            self.setup_cluster_nb_slots = other.setup_cluster_nb_slots;
        }
        if other.instance_count.is_some() {
            self.instance_count = other.instance_count;
        }
        if other.hardware.is_some() {
            self.hardware = other.hardware;
        }
    }

    /// Promote a partial config into a fully resolved one. Mandatory fields
    /// (`api_token`, `email`) must be present, otherwise a [`QarnotError::ConfigError`]
    /// is returned. Other fields fall back to their defaults.
    pub fn into_config(self) -> Result<QarnotConfig, QarnotError> {
        let api_token = self.api_token.ok_or_else(|| {
            QarnotError::ConfigError(
                "Missing 'api_token' in qarnot config. Run `cave qarnot config --token <TOKEN> --email <EMAIL>`.".to_string(),
            )
        })?;
        let email = self.email.ok_or_else(|| {
            QarnotError::ConfigError(
                "Missing 'email' in qarnot config. Run `cave qarnot config --token <TOKEN> --email <EMAIL>`.".to_string(),
            )
        })?;

        if api_token.trim().is_empty() {
            return Err(QarnotError::ConfigError("Empty 'api_token'".to_string()));
        }
        if email.trim().is_empty() {
            return Err(QarnotError::ConfigError("Empty 'email'".to_string()));
        }

        Ok(QarnotConfig {
            api_token,
            email,
            api_url: self.api_url.unwrap_or_else(|| DEFAULT_API_URL.to_string()),
            storage_url: self.storage_url,
            profile: self.profile.unwrap_or_else(|| DEFAULT_PROFILE.to_string()),
            docker_tag: self
                .docker_tag
                .unwrap_or_else(|| DEFAULT_DOCKER_TAG.to_string()),
            setup_cluster_nb_slots: self
                .setup_cluster_nb_slots
                .unwrap_or_else(|| DEFAULT_SLOTS.to_string()),
            instance_count: self.instance_count.unwrap_or(1),
            hardware: self
                .hardware
                .unwrap_or_else(|| DEFAULT_HARDWARE.to_string()),
        })
    }
}

/// Path to the user-wide qarnot configuration file (`~/.qarnotconfig`).
///
/// # Errors
/// Returns a [`QarnotError::ConfigError`] if the home directory cannot be
/// resolved on this platform.
pub fn global_config_path() -> Result<PathBuf, QarnotError> {
    dirs::home_dir()
        .map(|home| home.join(GLOBAL_CONFIG_FILENAME))
        .ok_or_else(|| QarnotError::ConfigError("Home directory not found".to_string()))
}

/// Path to the local override config (`./.qarnotconfig`).
pub fn local_config_path() -> PathBuf {
    PathBuf::from(LOCAL_CONFIG_FILENAME)
}

/// Read a partial config from disk. Returns an empty partial when the file
/// does not exist (used for the optional local override).
fn read_partial(path: &Path) -> Result<PartialQarnotConfig, QarnotError> {
    if !path.exists() {
        return Ok(PartialQarnotConfig::default());
    }
    let content = std::fs::read_to_string(path)
        .map_err(|e| QarnotError::ConfigError(format!("Cannot read {}: {}", path.display(), e)))?;
    serde_json::from_str::<PartialQarnotConfig>(&content)
        .map_err(|e| QarnotError::ConfigError(format!("Invalid JSON in {}: {}", path.display(), e)))
}

/// Read and merge the global and (optional) local Qarnot configuration files.
///
/// The global file is mandatory and must contain at least `api_token` and
/// `email`. The local file (`./.qarnotconfig`) is optional; any field it
/// defines overrides the value from the global file.
///
/// # Errors
/// - [`QarnotError::ConfigError`] if the global file is missing, malformed,
///   or doesn't contain the required credentials.
pub fn read_qarnot_config() -> Result<QarnotConfig, QarnotError> {
    let global_path = global_config_path()?;
    if !global_path.exists() {
        return Err(QarnotError::ConfigError(format!(
            "Qarnot config not found at {}. Run `cave qarnot config --token <TOKEN> --email <EMAIL>` first.",
            global_path.display()
        )));
    }

    let mut merged = read_partial(&global_path)?;
    let local = read_partial(&local_config_path())?;
    merged.merge(local);

    merged.into_config()
}

/// Write a [`PartialQarnotConfig`] to disk as pretty-printed JSON.
pub fn write_partial_config(path: &Path, config: &PartialQarnotConfig) -> Result<(), QarnotError> {
    let content = serde_json::to_string_pretty(config)
        .map_err(|e| QarnotError::ConfigError(format!("Serialization failed: {}", e)))?;
    std::fs::write(path, content)
        .map_err(|e| QarnotError::ConfigError(format!("Cannot write {}: {}", path.display(), e)))?;
    Ok(())
}

/// Write a fully resolved [`QarnotConfig`] to disk (used when running
/// `cave qarnot config` to produce a global file).
#[allow(dead_code)]
pub fn write_qarnot_config(path: &Path, config: &QarnotConfig) -> Result<(), QarnotError> {
    let content = serde_json::to_string_pretty(config)
        .map_err(|e| QarnotError::ConfigError(format!("Serialization failed: {}", e)))?;
    std::fs::write(path, content)
        .map_err(|e| QarnotError::ConfigError(format!("Cannot write {}: {}", path.display(), e)))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_overrides_global_with_local() {
        let mut global = PartialQarnotConfig {
            api_token: Some("tok".to_string()),
            email: Some("a@b".to_string()),
            docker_tag: Some("dev".to_string()),
            ..Default::default()
        };
        let local = PartialQarnotConfig {
            docker_tag: Some("17.1.0".to_string()),
            hardware: Some("custom-hw".to_string()),
            ..Default::default()
        };
        global.merge(local);
        assert_eq!(global.docker_tag.as_deref(), Some("17.1.0"));
        assert_eq!(global.hardware.as_deref(), Some("custom-hw"));
        assert_eq!(global.api_token.as_deref(), Some("tok"));
    }

    #[test]
    fn into_config_fills_defaults() {
        let partial = PartialQarnotConfig {
            api_token: Some("tok".to_string()),
            email: Some("a@b".to_string()),
            ..Default::default()
        };
        let cfg = partial.into_config().expect("should resolve");
        assert_eq!(cfg.api_url, DEFAULT_API_URL);
        assert_eq!(cfg.profile, DEFAULT_PROFILE);
        assert_eq!(cfg.docker_tag, DEFAULT_DOCKER_TAG);
        assert_eq!(cfg.instance_count, 1);
    }

    #[test]
    fn into_config_requires_token() {
        let partial = PartialQarnotConfig {
            email: Some("a@b".to_string()),
            ..Default::default()
        };
        assert!(partial.into_config().is_err());
    }

    #[test]
    fn into_config_requires_email() {
        let partial = PartialQarnotConfig {
            api_token: Some("tok".to_string()),
            ..Default::default()
        };
        assert!(partial.into_config().is_err());
    }
}
