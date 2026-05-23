//! High-level orchestration for the `cave submit` and `cave qarnot ...`
//! subcommands.
//!
//! Each public function in this module is dispatched directly from
//! [`crate::main`] and wraps the lower-level [`crate::qarnot`] primitives:
//! parse the `.export`, talk to the Qarnot REST API, deal with the S3 bucket,
//! update the local job registry, etc.

use crate::manage::CaveError;
use crate::qarnot::config::{
    self, global_config_path, local_config_path, PartialQarnotConfig, QarnotConfig,
};
use crate::qarnot::export_parser::parse_export_data_files;
use crate::qarnot::registry::{JobInfo, JobRegistry};
use crate::qarnot::task::TaskPayload;
use crate::qarnot::QarnotClient;
use chrono::Utc;
use colored::*;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

/// Default polling interval when `--wait` is set.
const POLL_INTERVAL_SECS: u64 = 15;

/// Generate a unique job name from the export file basename and a timestamp.
fn default_job_name(export_path: &Path) -> String {
    let stem = export_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("job");
    format!("cave-{}-{}", stem, Utc::now().format("%Y%m%d-%H%M%S"))
}

/// Sanitize a string so it can safely be used as an S3 bucket name.
///
/// Qarnot follows the AWS S3 naming rules (lowercase, alphanumeric, hyphens).
fn bucket_name_from_job(job_name: &str) -> String {
    let mut name: String = job_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    if !name.ends_with("-bucket") {
        name.push_str("-bucket");
    }
    name
}

/// Implementation of `cave submit`.
///
/// 1. Load the merged Qarnot config (global + local).
/// 2. Parse the `.export` to discover input files.
/// 3. Create the bucket and upload everything at its root.
/// 4. POST the task to the Qarnot API.
/// 5. Record the job in the local registry.
/// 6. Optionally wait for completion and download the results.
pub fn submit_qarnot(
    export_file: String,
    name: Option<String>,
    hardware: Option<String>,
    wait: bool,
) -> Result<(), CaveError> {
    let mut qarnot_config: QarnotConfig = config::read_qarnot_config()?;
    if let Some(hw) = hardware {
        qarnot_config.hardware = hw;
    }

    let export_path = PathBuf::from(&export_file);
    if !export_path.exists() {
        return Err(CaveError::FileNotFound(format!(
            "Export file not found: {}",
            export_path.display()
        )));
    }

    println!("{} {}", "Parsing".cyan(), export_path.display());
    let data_files = parse_export_data_files(&export_path)?;
    println!("  found {} input file(s)", data_files.len());

    let job_name = name.unwrap_or_else(|| default_job_name(&export_path));
    let bucket_name = bucket_name_from_job(&job_name);

    let client = QarnotClient::new(qarnot_config.clone())?;

    println!("{} bucket: {}", "Creating".cyan(), bucket_name.bold());
    let bucket = client.bucket(&bucket_name)?;
    bucket.create()?;

    println!("{} files to bucket...", "Uploading".cyan());
    let mut all_files: Vec<PathBuf> = vec![export_path.clone()];
    all_files.extend(data_files);
    bucket.upload_files(&all_files)?;
    println!("  {} {} file(s) uploaded", "✓".green(), all_files.len());

    let payload =
        TaskPayload::from_export_and_config(&export_path, &job_name, &bucket_name, &qarnot_config)?;

    println!("{} task to Qarnot...", "Submitting".cyan());
    let uuid = client.submit_task(&payload)?;

    println!();
    println!("{} task submitted!", "✓".green().bold());
    println!("  UUID:     {}", uuid.bold());
    println!("  Name:     {}", job_name);
    println!(
        "  Docker:   {} (slots: {})",
        qarnot_config.docker_tag, qarnot_config.setup_cluster_nb_slots
    );
    println!("  Hardware: {}", qarnot_config.hardware);

    let mut registry = JobRegistry::load().unwrap_or_default();
    let _ = registry.add(JobInfo {
        uuid: uuid.clone(),
        name: job_name.clone(),
        submitted_at: Utc::now(),
        export_file: export_path.to_string_lossy().to_string(),
        bucket_name: bucket_name.clone(),
        status: "Submitted".to_string(),
    });

    if wait {
        wait_and_download(&client, &uuid, &job_name, None)?;
    } else {
        println!();
        println!("{}", "Next steps:".bold());
        println!("  cave qarnot status   {}", uuid);
        println!("  cave qarnot download {}", uuid);
    }
    Ok(())
}

/// Poll the task status until it reaches a terminal state, then download the
/// results bucket.
fn wait_and_download(
    client: &QarnotClient,
    uuid: &str,
    job_name: &str,
    output_dir: Option<&Path>,
) -> Result<(), CaveError> {
    println!();
    println!(
        "{} for completion (poll every {}s)...",
        "Waiting".cyan(),
        POLL_INTERVAL_SECS
    );

    let mut last_state = String::new();
    loop {
        let status = client.get_task_status(uuid)?;
        if status.state != last_state {
            println!("  state: {}", status.state.bold());
            last_state = status.state.clone();
        }
        if status.is_terminal() {
            println!(
                "{} task finished with state '{}'",
                "✓".green(),
                status.state
            );
            // Update registry status (best-effort).
            if let Ok(mut registry) = JobRegistry::load() {
                let _ = registry.update_status(uuid, status.state.clone());
            }
            break;
        }
        thread::sleep(Duration::from_secs(POLL_INTERVAL_SECS));
    }

    let default_out = format!("{}-results", job_name);
    let out = output_dir.unwrap_or_else(|| Path::new(&default_out));
    download_results(client, uuid, out)
}

/// Implementation of `cave qarnot config`.
#[allow(clippy::too_many_arguments)]
pub fn qarnot_config_set(
    token: Option<String>,
    email: Option<String>,
    api_url: Option<String>,
    profile: Option<String>,
    docker_tag: Option<String>,
    slots: Option<String>,
    hardware: Option<String>,
    local: bool,
) -> Result<(), CaveError> {
    let target_path = if local {
        local_config_path()
    } else {
        global_config_path()?
    };

    // Load existing values so we only overwrite what the user provided.
    let mut existing: PartialQarnotConfig = if target_path.exists() {
        let content = std::fs::read_to_string(&target_path)?;
        serde_json::from_str(&content).unwrap_or_default()
    } else {
        PartialQarnotConfig::default()
    };

    if let Some(v) = token {
        existing.api_token = Some(v);
    }
    if let Some(v) = email {
        existing.email = Some(v);
    }
    if let Some(v) = api_url {
        existing.api_url = Some(v);
    }
    if let Some(v) = profile {
        existing.profile = Some(v);
    }
    if let Some(v) = docker_tag {
        existing.docker_tag = Some(v);
    }
    if let Some(v) = slots {
        existing.setup_cluster_nb_slots = Some(v);
    }
    if let Some(v) = hardware {
        existing.hardware = Some(v);
    }

    config::write_partial_config(&target_path, &existing)?;
    println!(
        "{} qarnot config saved to {}",
        "✓".green(),
        target_path.display()
    );
    if !local {
        println!("  (use --local to write a project-specific override)");
    }
    Ok(())
}

/// Implementation of `cave qarnot show`.
pub fn qarnot_config_show() -> Result<(), CaveError> {
    let cfg = config::read_qarnot_config()?;
    println!("{}", "Resolved Qarnot configuration:".bold());
    println!("  api_url:                 {}", cfg.api_url);
    println!(
        "  storage_url:             {}",
        cfg.storage_url
            .clone()
            .unwrap_or_else(|| "(auto)".to_string())
    );
    println!("  email:                   {}", cfg.email);
    let masked = mask_token(&cfg.api_token);
    println!("  api_token:               {}", masked);
    println!("  profile:                 {}", cfg.profile);
    println!("  docker_tag:              {}", cfg.docker_tag);
    println!("  setup_cluster_nb_slots:  {}", cfg.setup_cluster_nb_slots);
    println!("  instance_count:          {}", cfg.instance_count);
    println!("  hardware:                {}", cfg.hardware);
    Ok(())
}

fn mask_token(token: &str) -> String {
    if token.len() <= 8 {
        return "***".to_string();
    }
    format!("{}...{}", &token[..4], &token[token.len() - 4..])
}

/// Implementation of `cave qarnot list`.
pub fn qarnot_list_jobs() -> Result<(), CaveError> {
    let registry = JobRegistry::load()?;
    if registry.jobs.is_empty() {
        println!("No Qarnot jobs recorded.");
        return Ok(());
    }
    println!(
        "{:<38} {:<35} {:<22} {}",
        "UUID".bold(),
        "NAME".bold(),
        "SUBMITTED".bold(),
        "STATUS".bold()
    );
    for job in &registry.jobs {
        println!(
            "{:<38} {:<35} {:<22} {}",
            job.uuid,
            truncate(&job.name, 35),
            job.submitted_at.format("%Y-%m-%d %H:%M:%S"),
            job.status,
        );
    }
    Ok(())
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}…", &s[..max - 1])
    }
}

/// Implementation of `cave qarnot status`.
pub fn qarnot_status(uuid: &str) -> Result<(), CaveError> {
    let cfg = config::read_qarnot_config()?;
    let client = QarnotClient::new(cfg)?;
    let status = client.get_task_status(uuid)?;

    println!("{}", "Task status:".bold());
    println!("  UUID:                    {}", status.uuid);
    if let Some(name) = status.name {
        println!("  Name:                    {}", name);
    }
    println!("  State:                   {}", status.state.bold());
    if let Some(d) = status.creation_date {
        println!("  Creation date:           {}", d);
    }
    if let Some(d) = status.end_date {
        println!("  End date:                {}", d);
    }
    if let Some(c) = status.running_core_count {
        println!("  Running cores:           {}", c);
    }
    if let Some(c) = status.running_instance_count {
        println!("  Running instances:       {}", c);
    }

    // Best-effort: keep the registry up-to-date.
    if let Ok(mut registry) = JobRegistry::load() {
        let _ = registry.update_status(uuid, status.state);
    }
    Ok(())
}

/// Implementation of `cave qarnot download`.
pub fn qarnot_download(uuid: &str, output: Option<String>) -> Result<(), CaveError> {
    let cfg = config::read_qarnot_config()?;
    let client = QarnotClient::new(cfg)?;
    let default_dir = format!("{}-results", uuid);
    let out_dir = output.unwrap_or(default_dir);
    download_results(&client, uuid, Path::new(&out_dir))
}

/// Shared helper: figure out the bucket name for a UUID and download every
/// object into `output_dir`.
fn download_results(client: &QarnotClient, uuid: &str, output_dir: &Path) -> Result<(), CaveError> {
    // Try to find bucket name from the local registry first.
    let registry = JobRegistry::load().unwrap_or_default();
    let bucket_name = match registry.get(uuid) {
        Some(job) => job.bucket_name.clone(),
        None => {
            // No local record: tell the user we can't infer the bucket.
            // Falling back to the API would require parsing the task summary
            // (resourceBuckets), which is not yet wired through TaskStatus.
            let status = client.get_task_status(uuid)?;
            return Err(CaveError::QarnotError(format!(
                "Task {} is not in the local registry (state on Qarnot: {}). \
                 Downloads currently only work for jobs submitted from this machine.",
                uuid, status.state
            )));
        }
    };

    println!(
        "{} bucket '{}' into {}",
        "Downloading".cyan(),
        bucket_name.bold(),
        output_dir.display()
    );
    let bucket = client.bucket(&bucket_name)?;
    let n = bucket.download_all(output_dir)?;
    println!("{} downloaded {} object(s)", "✓".green(), n);
    Ok(())
}

/// Implementation of `cave qarnot stdout`.
pub fn qarnot_stdout(uuid: &str) -> Result<(), CaveError> {
    let cfg = config::read_qarnot_config()?;
    let client = QarnotClient::new(cfg)?;
    let out = client.get_stdout(uuid)?;
    print!("{}", out);
    Ok(())
}

/// Implementation of `cave qarnot stderr`.
pub fn qarnot_stderr(uuid: &str) -> Result<(), CaveError> {
    let cfg = config::read_qarnot_config()?;
    let client = QarnotClient::new(cfg)?;
    let err = client.get_stderr(uuid)?;
    print!("{}", err);
    Ok(())
}

/// Implementation of `cave qarnot abort`.
pub fn qarnot_abort(uuid: &str) -> Result<(), CaveError> {
    let cfg = config::read_qarnot_config()?;
    let client = QarnotClient::new(cfg)?;
    client.abort_task(uuid)?;
    println!("{} task {} aborted.", "✓".green(), uuid);
    if let Ok(mut registry) = JobRegistry::load() {
        let _ = registry.update_status(uuid, "Aborted".to_string());
    }
    Ok(())
}

/// Implementation of `cave qarnot delete`.
pub fn qarnot_delete(uuid: &str, purge: bool) -> Result<(), CaveError> {
    let cfg = config::read_qarnot_config()?;
    let client = QarnotClient::new(cfg)?;
    client.delete_task(uuid, purge)?;
    println!(
        "{} task {} deleted{}.",
        "✓".green(),
        uuid,
        if purge { " (with bucket)" } else { "" }
    );
    if let Ok(mut registry) = JobRegistry::load() {
        let _ = registry.remove(uuid);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_name_is_lowercase_and_safe() {
        let name = bucket_name_from_job("Cave-Job_42");
        assert!(name.starts_with("cave-job-42"));
        assert!(name.ends_with("-bucket"));
        assert!(name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
    }

    #[test]
    fn default_job_name_starts_with_cave_prefix() {
        let n = default_job_name(Path::new("/tmp/calcul.export"));
        assert!(n.starts_with("cave-calcul-"));
    }

    #[test]
    fn mask_token_short() {
        assert_eq!(mask_token("abc"), "***");
    }

    #[test]
    fn mask_token_long() {
        let t = "abcdefghijkl";
        let m = mask_token(t);
        assert!(m.starts_with("abcd"));
        assert!(m.ends_with("ijkl"));
        assert!(m.contains("..."));
    }
}
