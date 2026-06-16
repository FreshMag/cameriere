//! Command-line interface definition and conversion of CLI arguments into the
//! same operation structures used by the YAML configuration.
//!
//! CLI arguments always take precedence over configuration values; the
//! standalone subcommands build an operation entirely from flags.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use indexmap::IndexMap;

use crate::config::{Auth, GitCloneOp, ReplaceOp, Repository, ScriptOp, VarValue, VariableDef};
use crate::error::{CameriereError, Result};

/// Declarative project setup and execution workflows.
#[derive(Debug, Parser)]
#[command(name = "cameriere", version, about, long_about = None)]
pub struct Cli {
    /// Path to the configuration file.
    #[arg(long, global = true, value_name = "PATH")]
    pub config_file: Option<PathBuf>,

    /// Disable interactive prompts.
    #[arg(long, global = true)]
    pub non_interactive: bool,

    /// Enable verbose logging.
    #[arg(long, global = true)]
    pub verbose: bool,

    /// Suppress standard output.
    #[arg(long, global = true)]
    pub quiet: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Execute the workflow defined in the configuration file.
    Run,

    /// Clone one or more repositories.
    GitClone(GitCloneArgs),

    /// Replace variables inside files.
    Replace(ReplaceArgs),

    /// Run an external command.
    Script(ScriptArgs),
}

#[derive(Debug, Args)]
pub struct GitCloneArgs {
    /// Repository URL (repeatable).
    #[arg(long = "url", value_name = "URL", required = true)]
    pub urls: Vec<String>,

    /// Destination directory (only valid with a single `--url`).
    #[arg(long, value_name = "DIR")]
    pub destination: Option<String>,

    /// Branch to check out.
    #[arg(long)]
    pub branch: Option<String>,

    /// Overwrite existing destinations.
    #[arg(long)]
    pub force: bool,

    /// Maximum number of concurrent clones.
    #[arg(long)]
    pub concurrency: Option<usize>,

    /// Authentication username.
    #[arg(long)]
    pub username: Option<String>,

    /// Authentication password.
    #[arg(long)]
    pub password: Option<String>,

    /// Authentication token.
    #[arg(long)]
    pub token: Option<String>,
}

impl GitCloneArgs {
    pub fn into_operation(self) -> Result<GitCloneOp> {
        if self.destination.is_some() && self.urls.len() > 1 {
            return Err(CameriereError::user_input(
                "--destination can only be used with a single --url",
            ));
        }

        let auth = build_auth(self.username, self.password, self.token);
        let repositories = self
            .urls
            .into_iter()
            .map(|url| Repository {
                url,
                destination: self.destination.clone(),
                branch: self.branch.clone(),
                auth: None,
                force: None,
            })
            .collect();

        Ok(GitCloneOp {
            name: None,
            repositories,
            auth,
            concurrency: self.concurrency,
            force: self.force,
        })
    }
}

#[derive(Debug, Args)]
pub struct ReplaceArgs {
    /// Directory to search.
    #[arg(long, default_value = ".")]
    pub directory: String,

    /// Variable assignment `KEY=VALUE` (repeatable).
    #[arg(long = "var", value_name = "KEY=VALUE")]
    pub vars: Vec<String>,

    /// Include glob (repeatable).
    #[arg(long = "include", value_name = "GLOB")]
    pub include: Vec<String>,

    /// Exclude glob (repeatable).
    #[arg(long = "exclude", value_name = "GLOB")]
    pub exclude: Vec<String>,

    /// Opening delimiter.
    #[arg(long)]
    pub start_delimiter: Option<String>,

    /// Closing delimiter.
    #[arg(long)]
    pub end_delimiter: Option<String>,

    /// Leave unresolved variables in place instead of failing.
    #[arg(long)]
    pub skip_unresolved: bool,

    /// Suppress warnings and statistics.
    #[arg(long)]
    pub silent: bool,

    /// Disable parallel file processing.
    #[arg(long)]
    pub no_parallel: bool,
}

impl ReplaceArgs {
    pub fn into_operation(self) -> Result<ReplaceOp> {
        let mut variables: IndexMap<String, VariableDef> = IndexMap::new();
        for raw in &self.vars {
            let (key, value) = parse_kv(raw)?;
            variables.insert(key, VariableDef::Literal(VarValue::String(value)));
        }

        Ok(ReplaceOp {
            name: None,
            directory: self.directory,
            variables,
            include: self.include,
            exclude: self.exclude,
            parallel: !self.no_parallel,
            start_delimiter: self.start_delimiter,
            end_delimiter: self.end_delimiter,
            skip_unresolved: self.skip_unresolved,
            silent: self.silent,
        })
    }
}

#[derive(Debug, Args)]
pub struct ScriptArgs {
    /// The command to run.
    #[arg(value_name = "COMMAND")]
    pub command: String,

    /// Arguments passed to the command (everything after `--`).
    #[arg(
        value_name = "ARGS",
        trailing_var_arg = true,
        allow_hyphen_values = true
    )]
    pub args: Vec<String>,

    /// Working directory for the command.
    #[arg(long)]
    pub cwd: Option<String>,

    /// Environment assignment `KEY=VALUE` (repeatable).
    #[arg(long = "env", value_name = "KEY=VALUE")]
    pub env: Vec<String>,

    /// Continue even if the command exits non-zero.
    #[arg(long)]
    pub continue_on_error: bool,

    /// Attach stdin to the command.
    #[arg(long)]
    pub stdin: bool,
}

impl ScriptArgs {
    pub fn into_operation(self) -> Result<ScriptOp> {
        let mut env = std::collections::HashMap::new();
        for raw in &self.env {
            let (key, value) = parse_kv(raw)?;
            env.insert(key, value);
        }

        Ok(ScriptOp {
            name: None,
            command: self.command,
            args: self.args,
            cwd: self.cwd,
            env,
            continue_on_error: self.continue_on_error,
            stdin: self.stdin,
        })
    }
}

fn build_auth(
    username: Option<String>,
    password: Option<String>,
    token: Option<String>,
) -> Option<Auth> {
    if username.is_none() && password.is_none() && token.is_none() {
        return None;
    }
    Some(Auth {
        username,
        password,
        token,
    })
}

/// Parse a `KEY=VALUE` assignment.
fn parse_kv(raw: &str) -> Result<(String, String)> {
    match raw.split_once('=') {
        Some((k, v)) if !k.is_empty() => Ok((k.to_string(), v.to_string())),
        _ => Err(CameriereError::user_input(format!(
            "invalid assignment '{raw}' (expected KEY=VALUE)"
        ))),
    }
}
