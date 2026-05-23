//! Qarnot Task data model.
//!
//! Mirrors the JSON payload expected by the Qarnot REST API
//! (`POST /tasks`) and the response of `GET /tasks/{uuid}`.
//!
//! The exact shape was derived by capturing the JSON body sent by the
//! official Python SDK when submitting a single-instance code_aster task.

use crate::qarnot::config::QarnotConfig;
use crate::qarnot::error::QarnotError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// Hardware constraint passed to Qarnot to pin the job on a specific machine
/// type. Currently only `SpecificHardwareConstraint` is supported.
///
/// The wire format is `{"discriminator": "...", "specificationKey": "..."}`
/// (see `qarnot/hardware_constraint.py:SpecificHardware`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareConstraint {
    pub discriminator: String,
    #[serde(rename = "specificationKey")]
    pub specification_key: String,
}

impl HardwareConstraint {
    /// Build a `SpecificHardwareConstraint` targeting the given machine id.
    pub fn specific(value: impl Into<String>) -> Self {
        Self {
            discriminator: "SpecificHardwareConstraint".to_string(),
            specification_key: value.into(),
        }
    }
}

/// Element of the `advancedResourceBuckets` array. Cave never needs filtering
/// nor resource transformation, but the keys must be present (the SDK sends
/// empty objects `{}`, not `null`).
#[derive(Debug, Clone, Serialize)]
pub struct AdvancedResourceBucket {
    #[serde(rename = "bucketName")]
    pub bucket_name: String,
    pub filtering: serde_json::Value,
    #[serde(rename = "resourcesTransformation")]
    pub resources_transformation: serde_json::Value,
    #[serde(rename = "cacheTTLSec")]
    pub cache_ttl_sec: Option<u32>,
}

impl AdvancedResourceBucket {
    fn new(bucket_name: impl Into<String>) -> Self {
        Self {
            bucket_name: bucket_name.into(),
            filtering: serde_json::json!({}),
            resources_transformation: serde_json::json!({}),
            cache_ttl_sec: None,
        }
    }
}

/// Object passed as `dependencies`.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Dependencies {
    #[serde(rename = "dependsOn")]
    pub depends_on: Vec<String>,
}

/// Object passed as `retrySettings`.
#[derive(Debug, Clone, Serialize, Default)]
pub struct RetrySettings {
    #[serde(rename = "maxTotalRetries")]
    pub max_total_retries: Option<u32>,
    #[serde(rename = "maxPerInstanceRetries")]
    pub max_per_instance_retries: Option<u32>,
}

/// Object passed as `privileges`.
#[derive(Debug, Clone, Serialize)]
pub struct Privileges {
    #[serde(rename = "exportApiAndStorageCredentialsInEnvironment")]
    pub export_credentials: bool,
}

impl Default for Privileges {
    fn default() -> Self {
        Self {
            export_credentials: false,
        }
    }
}

/// Payload sent to `POST /tasks`.
///
/// Faithful mirror of the JSON produced by `qarnot/task.py:_to_json()` in the
/// Python SDK. Fields are serialized in the same order as the SDK output for
/// easy diffing.
#[derive(Debug, Clone, Serialize)]
pub struct TaskPayload {
    pub name: String,
    pub profile: String,
    #[serde(rename = "poolUuid")]
    pub pool_uuid: Option<String>,
    #[serde(rename = "jobUuid")]
    pub job_uuid: Option<String>,
    pub constants: Vec<KeyValue>,
    pub constraints: Vec<KeyValue>,
    #[serde(rename = "forcedConstants")]
    pub forced_constants: Vec<serde_json::Value>,
    pub dependencies: Dependencies,
    #[serde(rename = "waitForPoolResourcesSynchronization")]
    pub wait_for_pool_resources_synchronization: Option<bool>,
    #[serde(rename = "uploadResultsOnCancellation")]
    pub upload_results_on_cancellation: Option<bool>,
    pub labels: HashMap<String, String>,
    #[serde(rename = "advancedResourceBuckets")]
    pub advanced_resource_buckets: Vec<AdvancedResourceBucket>,
    #[serde(rename = "resultBucket")]
    pub result_bucket: String,
    #[serde(rename = "instanceCount")]
    pub instance_count: u32,
    pub tags: Vec<String>,
    #[serde(rename = "autoDeleteOnCompletion")]
    pub auto_delete_on_completion: bool,
    #[serde(rename = "completionTimeToLive")]
    pub completion_time_to_live: String,
    #[serde(rename = "hardwareConstraints")]
    pub hardware_constraints: Vec<HardwareConstraint>,
    #[serde(rename = "defaultResourcesCacheTTLSec")]
    pub default_resources_cache_ttl_sec: Option<u32>,
    pub privileges: Privileges,
    #[serde(rename = "retrySettings")]
    pub retry_settings: RetrySettings,
    #[serde(rename = "forcedNetworkRules")]
    pub forced_network_rules: Vec<serde_json::Value>,
}

/// Qarnot uses an array of `{key, value}` objects for constants, not a flat
/// map.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyValue {
    pub key: String,
    pub value: String,
}

impl KeyValue {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }
}

impl TaskPayload {
    /// Build a [`TaskPayload`] from an `.export` file path, a job name and a
    /// resolved [`QarnotConfig`].
    ///
    /// The export filename (without its directory) is passed verbatim as the
    /// `CA_EXPORT_FILE` constant since files are uploaded at the bucket root.
    pub fn from_export_and_config(
        export_path: &Path,
        job_name: &str,
        bucket_name: &str,
        config: &QarnotConfig,
    ) -> Result<Self, QarnotError> {
        let export_filename = export_path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| {
                QarnotError::ConfigError(format!("Invalid export path: {}", export_path.display()))
            })?;

        let constants = vec![
            KeyValue::new("DOCKER_TAG", config.docker_tag.clone()),
            KeyValue::new(
                "SETUP_CLUSTER_NB_SLOTS",
                config.setup_cluster_nb_slots.clone(),
            ),
            KeyValue::new("CA_EXPORT_FILE", export_filename),
        ];

        Ok(TaskPayload {
            name: job_name.to_string(),
            profile: config.profile.clone(),
            pool_uuid: None,
            job_uuid: None,
            constants,
            constraints: Vec::new(),
            forced_constants: Vec::new(),
            dependencies: Dependencies::default(),
            wait_for_pool_resources_synchronization: None,
            upload_results_on_cancellation: None,
            labels: HashMap::new(),
            advanced_resource_buckets: vec![AdvancedResourceBucket::new(bucket_name)],
            result_bucket: bucket_name.to_string(),
            instance_count: config.instance_count,
            tags: Vec::new(),
            auto_delete_on_completion: false,
            completion_time_to_live: "00:00:00".to_string(),
            hardware_constraints: vec![HardwareConstraint::specific(config.hardware.clone())],
            default_resources_cache_ttl_sec: None,
            privileges: Privileges::default(),
            retry_settings: RetrySettings::default(),
            forced_network_rules: Vec::new(),
        })
    }
}

/// Response of `POST /tasks` (only the fields cave needs).
#[derive(Debug, Clone, Deserialize)]
pub struct TaskSubmitResponse {
    pub uuid: String,
}

/// Response of `GET /tasks/{uuid}` (subset of fields).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStatus {
    pub uuid: String,
    pub name: Option<String>,
    pub state: String,
    #[serde(default)]
    pub creation_date: Option<String>,
    #[serde(default)]
    pub end_date: Option<String>,
    #[serde(default)]
    pub running_core_count: Option<u32>,
    #[serde(default)]
    pub running_instance_count: Option<u32>,
}

impl TaskStatus {
    /// `true` when the task has reached a terminal state (success or failure).
    pub fn is_terminal(&self) -> bool {
        matches!(
            self.state.as_str(),
            "Success" | "Failure" | "Cancelled" | "PartiallyCancelled"
        )
    }
}

/// Convenience helper to convert a flat `key: value` map into the Qarnot
/// `[{key, value}]` format. Useful for tests.
#[allow(dead_code)]
pub fn map_to_constants(map: HashMap<String, String>) -> Vec<KeyValue> {
    map.into_iter().map(|(k, v)| KeyValue::new(k, v)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qarnot::config::PartialQarnotConfig;

    fn sample_config() -> QarnotConfig {
        let mut p = PartialQarnotConfig::default();
        p.api_token = Some("tok".to_string());
        p.email = Some("a@b".to_string());
        p.docker_tag = Some("17.1.0".to_string());
        p.setup_cluster_nb_slots = Some("16".to_string());
        p.hardware = Some("hw-id".to_string());
        p.into_config().unwrap()
    }

    #[test]
    fn payload_uses_export_basename() {
        let cfg = sample_config();
        let path = Path::new("/tmp/calcul/calcul.export");
        let payload =
            TaskPayload::from_export_and_config(path, "job-1", "job-1-bucket", &cfg).unwrap();

        let ca_export = payload
            .constants
            .iter()
            .find(|c| c.key == "CA_EXPORT_FILE")
            .unwrap();
        assert_eq!(ca_export.value, "calcul.export");

        assert_eq!(payload.advanced_resource_buckets.len(), 1);
        assert_eq!(
            payload.advanced_resource_buckets[0].bucket_name,
            "job-1-bucket"
        );
        assert_eq!(payload.result_bucket, "job-1-bucket");
        assert_eq!(payload.profile, "code-aster");
        assert_eq!(payload.instance_count, 1);
    }

    #[test]
    fn payload_serializes_with_sdk_fields() {
        let cfg = sample_config();
        let path = Path::new("calcul.export");
        let payload = TaskPayload::from_export_and_config(path, "job-1", "bucket-1", &cfg).unwrap();
        let json = serde_json::to_string(&payload).unwrap();

        // Sanity checks against the SDK payload captured live.
        assert!(json.contains("\"instanceCount\""));
        assert!(json.contains("\"advancedResourceBuckets\""));
        assert!(json.contains("\"resultBucket\""));
        assert!(json.contains("\"hardwareConstraints\""));
        assert!(json.contains("\"dependencies\""));
        assert!(json.contains("\"dependsOn\""));
        assert!(json.contains("\"discriminator\""));
        assert!(json.contains("\"specificationKey\""));
        assert!(json.contains("\"completionTimeToLive\""));
        assert!(json.contains("\"privileges\""));
        assert!(json.contains("\"retrySettings\""));
        assert!(json.contains("DOCKER_TAG"));
        // Ensure we don't send the wrong fields anymore.
        assert!(!json.contains("\"resourceBuckets\""));
        assert!(!json.contains("\"type\":\"SpecificHardware\""));
    }

    #[test]
    fn hardware_constraint_uses_specification_key() {
        let hc = HardwareConstraint::specific("hw-key");
        let json = serde_json::to_string(&hc).unwrap();
        assert!(json.contains("\"discriminator\":\"SpecificHardwareConstraint\""));
        assert!(json.contains("\"specificationKey\":\"hw-key\""));
    }

    #[test]
    fn task_status_terminal_states() {
        let s = TaskStatus {
            uuid: "u".to_string(),
            name: None,
            state: "Success".to_string(),
            creation_date: None,
            end_date: None,
            running_core_count: None,
            running_instance_count: None,
        };
        assert!(s.is_terminal());

        let running = TaskStatus {
            state: "FullyExecuting".to_string(),
            ..s
        };
        assert!(!running.is_terminal());
    }

    /// Compare cave's payload key set against the JSON body actually sent by
    /// the official Python SDK (captured live with `sniff_qarnot_payload.py`).
    ///
    /// This guards us against regressions where we accidentally drop or
    /// rename a top-level key the API requires.
    #[test]
    fn payload_top_level_keys_match_python_sdk() {
        let cfg = sample_config();
        let path = Path::new("calcul_data/calcul.export");
        let payload =
            TaskPayload::from_export_and_config(path, "job-1", "job-1-bucket", &cfg).unwrap();
        let value = serde_json::to_value(&payload).unwrap();
        let obj = value.as_object().expect("payload is a JSON object");

        // Exact set of top-level keys produced by qarnot/task.py:_to_json().
        let expected_keys = [
            "name",
            "profile",
            "poolUuid",
            "jobUuid",
            "constants",
            "constraints",
            "forcedConstants",
            "dependencies",
            "waitForPoolResourcesSynchronization",
            "uploadResultsOnCancellation",
            "labels",
            "advancedResourceBuckets",
            "resultBucket",
            "instanceCount",
            "tags",
            "autoDeleteOnCompletion",
            "completionTimeToLive",
            "hardwareConstraints",
            "defaultResourcesCacheTTLSec",
            "privileges",
            "retrySettings",
            "forcedNetworkRules",
        ];
        for key in &expected_keys {
            assert!(
                obj.contains_key(*key),
                "missing top-level key '{}' in payload",
                key
            );
        }
    }
}
