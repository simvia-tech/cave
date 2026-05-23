//! Entry point for the `cave` CLI application.
//!
//! This binary orchestrates user commands by parsing CLI arguments
//! and dispatching them to the corresponding module functions.
//! Errors are handled per-command and printed to `stderr` before exiting
//! with a non-zero status when necessary.
//!
//! The structure of the cli is described in the cli.rs file. It's in this file you can
//! modify the cli's commands.

mod cli;
mod config;
mod docker;
mod manage;
mod qarnot;
mod qarnot_commands;
mod telemetry;

use clap::Parser;
use cli::{Cli, Command, ConfigAction, QarnotAction};
use config::*;
use env_logger::Builder;
use log::debug;
use log::LevelFilter;
use manage::*;
use qarnot_commands::*;
use std::env;
use std::io;
use std::process;

fn init_logging() {
    let debug_enabled = env::var("CAVE_DEBUG").map(|v| v == "true").unwrap_or(false);

    let mut builder = Builder::new();
    if debug_enabled {
        builder.filter_level(LevelFilter::Debug);
    } else {
        builder.filter_level(LevelFilter::Info);
    }

    builder.init();
}

/// Entry point for the `cave` CLI binary.
///
/// This function:
/// 1. Parses the CLI arguments and subcommands using [Clap](https://docs.rs/clap).
/// 2. Loads the user configuration.
/// 3. Matches the chosen subcommand and dispatches it to the relevant handler.
/// 4. Prints errors to `stderr` and exits with code `1` if a command fails.
///
/// # Errors
/// Returns any [`io::Error`] if CLI parsing, config reading, or underlying commands fail.
/// Errors from subcommands are printed and cause an exit with code `1`.
fn main() -> io::Result<()> {
    init_logging();
    debug!("Mode debug activé");
    let args = Cli::parse();
    let _ = match read_config() {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("{}", e);
            process::exit(1);
        }
    };

    // If auto_release_check is enabled, check for new cave release
    if let Ok(cfg) = read_config() {
        if cfg.auto_release_check {
            let current = env!("CARGO_PKG_VERSION");
            if let Err(e) = check_latest_version(current) {
                eprintln!("Failed to check for updates: {}", e);
            }
        }
    }

    let result = match args.command {
        Command::Use { version } => set_version(version, true),
        Command::Pin { version } => set_version(version, false),
        Command::Run { args } => run_aster(&args),
        Command::Shell {} => shell_aster(),
        Command::List { prefix } => print_local_versions(prefix.unwrap_or_default()),
        Command::Available { prefix } => print_remote_versions(prefix.unwrap_or_default()),
        Command::Config { action } => {
            match action {
                ConfigAction::EnableAutoUpdate => set_auto_update(true),
                ConfigAction::DisableAutoUpdate => set_auto_update(false),
                ConfigAction::EnableUpdateCheck => set_auto_release_check(true),
                ConfigAction::DisableUpdateCheck => set_auto_release_check(false),
                ConfigAction::EnableUsageTracking => set_version_tracking(true),
                ConfigAction::DisableUsageTracking => set_version_tracking(false),
                // TODO : uncomment to have registry option
                //
                // ConfigAction::SetRegistry { repo, user, token } => {
                //     set_registry(Some(Registry { repo, user, token }))
                // }
                // ConfigAction::EraseRegistry => set_registry(None),
            }
        }
        Command::Submit {
            export_file,
            name,
            hardware,
            wait,
        } => submit_qarnot(export_file, name, hardware, wait),
        Command::Qarnot { action } => match action {
            QarnotAction::Config {
                token,
                email,
                api_url,
                profile,
                docker_tag,
                slots,
                hardware,
                local,
            } => qarnot_config_set(
                token, email, api_url, profile, docker_tag, slots, hardware, local,
            ),
            QarnotAction::Show => qarnot_config_show(),
            QarnotAction::List => qarnot_list_jobs(),
            QarnotAction::Status { uuid } => qarnot_status(&uuid),
            QarnotAction::Download { uuid, output } => qarnot_download(&uuid, output),
            QarnotAction::Stdout { uuid } => qarnot_stdout(&uuid),
            QarnotAction::Stderr { uuid } => qarnot_stderr(&uuid),
            QarnotAction::Abort { uuid } => qarnot_abort(&uuid),
            QarnotAction::Delete { uuid, purge } => qarnot_delete(&uuid, purge),
        },
    };

    if let Err(e) = result {
        eprintln!("{}", e);
        process::exit(1);
    }

    Ok(())
}
