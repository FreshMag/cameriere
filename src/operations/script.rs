//! The `script` operation.
//!
//! Runs an external command, streaming stdout/stderr in real time by inheriting
//! the parent's standard streams. The merged environment (process + `.env` +
//! resolved variables + operation-specific `env`) is injected into the child.
//! A non-zero exit fails the workflow unless `continue_on_error` is set.

use std::process::Stdio;

use tokio::process::Command;

use crate::config::ScriptOp;
use crate::context::ExecutionContext;
use crate::error::{CameriereError, Result};
use crate::ui;
use crate::variables::ResolvedVars;

/// Execute a `script` operation.
pub async fn run(op: &ScriptOp, ctx: &ExecutionContext, global: &ResolvedVars) -> Result<()> {
    let mut command = Command::new(&op.command);
    command.args(&op.args);

    // Environment injection, lowest to highest precedence.
    for (k, v) in ctx.env.iter() {
        command.env(k, v);
    }
    for (k, v) in global.iter() {
        command.env(k, v);
    }
    for (k, v) in &op.env {
        command.env(k, ctx.env.expand(v));
    }

    if let Some(cwd) = &op.cwd {
        command.current_dir(ctx.resolve_path(cwd));
    } else {
        command.current_dir(&ctx.working_dir);
    }

    // Stream output in real time by inheriting the parent's streams.
    command.stdout(Stdio::inherit());
    command.stderr(Stdio::inherit());
    command.stdin(if op.stdin {
        Stdio::inherit()
    } else {
        Stdio::null()
    });

    if ctx.verbose {
        tracing::debug!("running: {} {}", op.command, op.args.join(" "));
    }

    let status = command.status().await.map_err(|e| {
        CameriereError::execution("script", format!("failed to launch '{}': {e}", op.command))
    })?;

    if status.success() {
        return Ok(());
    }

    let code_desc = status
        .code()
        .map(|c| format!("exit code {c}"))
        .unwrap_or_else(|| "terminated by signal".to_string());

    if op.continue_on_error {
        if !ctx.quiet {
            ui::warn(&format!(
                "command '{}' exited with {code_desc}; continuing",
                op.command
            ));
        }
        return Ok(());
    }

    Err(CameriereError::execution(
        "script",
        format!("command '{}' exited with {code_desc}", op.command),
    ))
}
