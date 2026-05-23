use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = env!("CARGO_PKG_NAME"), version = env!("CARGO_PKG_VERSION"))]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    ///Define the default version
    Use {
        ///Code aster version : stable, testing or under this format : 1x.x.xx
        version: String,
    },
    ///Define the directory version
    Pin {
        ///Code aster version : stable, testing or under this format : 1x.x.xx
        version: String,
    },
    ///Run code_aster
    #[command(override_usage = "cave run -- [ARGS]")]
    Run {
        ///Optional args followed by export file
        #[arg(trailing_var_arg = true)]
        #[arg(value_name = "ARGS")]
        args: Vec<String>,
    },
    ///Start an interactive shell in the container
    Shell,
    ///List downloaded images
    List {
        ///Optionnal Expression to match, ex : "cave list 16"
        prefix: Option<String>,
    },
    ///List available images on dockerhub
    Available {
        ///Optionnal Expression to match, ex : "cave list 16"
        prefix: Option<String>,
    },
    ///Configurate cave
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Submit a code_aster job to Qarnot cloud
    Submit {
        /// Path to the .export file to submit.
        export_file: String,
        /// Optional job name (default: derived from the export filename).
        #[arg(short, long)]
        name: Option<String>,
        /// Override the hardware constraint configured in .qarnotconfig.
        #[arg(long)]
        hardware: Option<String>,
        /// Wait for the task to complete and download results in the current directory.
        #[arg(short, long)]
        wait: bool,
    },
    /// Manage Qarnot cloud jobs
    Qarnot {
        #[command(subcommand)]
        action: QarnotAction,
    },
}

#[derive(Subcommand, Debug)]
pub enum QarnotAction {
    /// Configure Qarnot credentials and defaults.
    Config {
        /// Qarnot API token.
        #[arg(long)]
        token: Option<String>,
        /// Qarnot account email (used as S3 access key id).
        #[arg(long)]
        email: Option<String>,
        /// Override the API URL (defaults to https://api.qarnot.com).
        #[arg(long)]
        api_url: Option<String>,
        /// Profile name (defaults to "code-aster").
        #[arg(long)]
        profile: Option<String>,
        /// Docker tag passed as the DOCKER_TAG constant.
        #[arg(long)]
        docker_tag: Option<String>,
        /// Number of cluster slots (constant SETUP_CLUSTER_NB_SLOTS).
        #[arg(long)]
        slots: Option<String>,
        /// Hardware constraint string.
        #[arg(long)]
        hardware: Option<String>,
        /// Write to ./.qarnotconfig (local override) instead of ~/.qarnotconfig.
        #[arg(long)]
        local: bool,
    },
    /// Show the resolved Qarnot configuration (global + local merge).
    Show,
    /// List jobs submitted from this machine.
    List,
    /// Show the status of a Qarnot job.
    Status {
        /// Job UUID.
        uuid: String,
    },
    /// Download the result bucket of a Qarnot job into a local directory.
    Download {
        /// Job UUID.
        uuid: String,
        /// Output directory (defaults to ./<job-name>-results).
        #[arg(short, long)]
        output: Option<String>,
    },
    /// Print the stdout accumulated by a Qarnot job.
    Stdout {
        /// Job UUID.
        uuid: String,
    },
    /// Print the stderr accumulated by a Qarnot job.
    Stderr {
        /// Job UUID.
        uuid: String,
    },
    /// Abort a running Qarnot job.
    Abort {
        /// Job UUID.
        uuid: String,
    },
    /// Delete a Qarnot job (and optionally its bucket).
    Delete {
        /// Job UUID.
        uuid: String,
        /// Also delete the associated bucket.
        #[arg(long)]
        purge: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum ConfigAction {
    /// Activate auto update for stable/testing versions
    EnableAutoUpdate,
    /// Deactivate auto update for stable/testing versions (default)
    DisableAutoUpdate,
    /// Enable automatic new cave release check (default)
    EnableUpdateCheck,
    /// Disable automatic new cave release check
    DisableUpdateCheck,
    // TODO : uncomment to have registry option
    //
    // ///Define a personnal registry
    // SetRegistry {
    //     ///Repository
    //     repo : String,
    //     ///Username
    //     user : String,
    //     ///Personal Access Token (PAT)
    //     token : String
    // },
    // ///Erase the personal registry
    // EraseRegistry,
    ///Enable version usage tracking (default)
    EnableUsageTracking,
    ///Disable version usage tracking
    DisableUsageTracking,
}
