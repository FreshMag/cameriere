//! Operation executors and workflow orchestration.
//!
//! Operations execute sequentially in declaration order. Each operation may use
//! internal parallelism (concurrent clones, parallel file substitution).

pub mod git_clone;
pub mod replace;
pub mod script;

use crate::config::{Config, Operation};
use crate::context::ExecutionContext;
use crate::error::Result;
use crate::ui;
use crate::variables::{resolve_all, ResolveOptions, ResolvedVars};

/// Run an entire workflow: resolve global variables, then execute every
/// operation in order.
pub async fn run_workflow(config: &Config, ctx: &ExecutionContext) -> Result<()> {
    let global = resolve_all(
        &config.variables,
        &ctx.env,
        ResolveOptions {
            interactive: ctx.interactive,
            skip_unresolved: false,
        },
    )?;

    let total = config.operations.len();
    for (idx, op) in config.operations.iter().enumerate() {
        if !ctx.quiet {
            ui::heading(&format!("[{}/{}] {}", idx + 1, total, op.display_name()));
        }
        run_operation(op, ctx, &global).await?;
    }

    if !ctx.quiet {
        ui::success("workflow completed");
    }

    Ok(())
}

/// Dispatch a single operation to its executor.
pub async fn run_operation(
    op: &Operation,
    ctx: &ExecutionContext,
    global: &ResolvedVars,
) -> Result<()> {
    match op {
        Operation::GitClone(o) => git_clone::run(o, ctx).await,
        Operation::Replace(o) => replace::run(o, ctx, global).await,
        Operation::Script(o) => script::run(o, ctx, global).await,
    }
}
