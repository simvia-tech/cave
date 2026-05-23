//! Qarnot integration for cave.
//!
//! Provides everything cave needs to submit, monitor and retrieve code_aster
//! jobs running on Qarnot's cloud:
//!
//! - [`config`]        : reading/merging the user configuration files.
//! - [`error`]         : Qarnot-specific error type.
//! - [`task`]          : data model for the REST payloads.
//! - [`bucket`]        : S3-compatible storage helpers.
//! - [`client`]        : the actual HTTP client.
//! - [`export_parser`] : minimal `.export` parser used to discover input files.
//! - [`registry`]      : local registry of submitted jobs.

pub mod bucket;
pub mod client;
pub mod config;
pub mod error;
pub mod export_parser;
pub mod registry;
pub mod task;

pub use client::QarnotClient;
#[allow(unused_imports)]
pub use config::{read_qarnot_config, QarnotConfig};
#[allow(unused_imports)]
pub use error::QarnotError;
