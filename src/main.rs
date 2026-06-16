//! Cameriere — declarative project setup and execution workflows.

mod cli;
mod config;
mod context;
mod env;
mod error;
mod operations;
mod template;
mod ui;
mod variables;

use std::path::{Path, PathBuf};

use clap::Parser;
use tracing_subscriber::EnvFilter;

use crate::cli::{Cli, Command};
use crate::config::Config;
use crate::context::ExecutionContext;
use crate::env::EnvMap;
use crate::error::{CameriereError, ExitCode, Result};
use crate::variables::ResolvedVars;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    init_tracing(cli.verbose, cli.quiet);

    let exit_code = match run(cli).await {
        Ok(()) => ExitCode::Success,
        Err(err) => {
            ui::error_block(&err.to_string(), &err.help());
            err.exit_code()
        }
    };

    std::process::exit(exit_code.code());
}

async fn run(cli: Cli) -> Result<()> {
    let working_dir = std::env::current_dir().map_err(|e| {
        CameriereError::user_input(format!("could not determine working directory: {e}"))
    })?;

    let interactive = !cli.non_interactive && ui::stdout_is_tty();
    let verbose = cli.verbose;
    let quiet = cli.quiet;

    match cli.command {
        Command::Run => {
            let config_path = config::discover(cli.config_file.as_deref(), &working_dir)?;
            let env = EnvMap::load_for_config(&config_path);
            let config = Config::load(&config_path)?;
            let config_dir = config_path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| working_dir.clone());

            let ctx = ExecutionContext {
                working_dir,
                config_dir,
                env,
                interactive,
                verbose,
                quiet,
            };

            operations::run_workflow(&config, &ctx).await
        }

        Command::GitClone(args) => {
            let op = args.into_operation()?;
            let ctx = standalone_context(working_dir, interactive, verbose, quiet);
            operations::git_clone::run(&op, &ctx).await
        }

        Command::Replace(args) => {
            let op = args.into_operation()?;
            let ctx = standalone_context(working_dir, interactive, verbose, quiet);
            operations::replace::run(&op, &ctx, &ResolvedVars::new()).await
        }

        Command::Script(args) => {
            let op = args.into_operation()?;
            let ctx = standalone_context(working_dir, interactive, verbose, quiet);
            operations::script::run(&op, &ctx, &ResolvedVars::new()).await
        }
    }
}

/// Build an execution context for standalone subcommands, loading `.env` from
/// the working directory.
fn standalone_context(
    working_dir: PathBuf,
    interactive: bool,
    verbose: bool,
    quiet: bool,
) -> ExecutionContext {
    let env_anchor = working_dir.join("cameriere.yaml");
    let env = EnvMap::load_for_config(&env_anchor);
    ExecutionContext {
        config_dir: working_dir.clone(),
        working_dir,
        env,
        interactive,
        verbose,
        quiet,
    }
}

/// Configure tracing-based logging. Verbosity is driven by flags, overridable
/// via `RUST_LOG`.
fn init_tracing(verbose: bool, quiet: bool) {
    let default = if quiet {
        "error"
    } else if verbose {
        "debug"
    } else {
        "warn"
    };

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .without_time()
        .with_target(false)
        .try_init();
}
