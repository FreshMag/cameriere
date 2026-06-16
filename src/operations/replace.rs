//! The `replace` operation.
//!
//! Walks a directory, selects files via include/exclude globs, and performs
//! delimiter-based variable substitution. Substitution can run in parallel
//! across files. Unresolved placeholders either abort the run or are left in
//! place with a warning, depending on `skip_unresolved`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use globset::{Glob, GlobSet, GlobSetBuilder};
use rayon::prelude::*;

use crate::config::ReplaceOp;
use crate::context::ExecutionContext;
use crate::error::{CameriereError, Result};
use crate::template::{substitute, Delimiters};
use crate::ui;
use crate::variables::{resolve_all, ResolveOptions, ResolvedVars};

/// Per-file substitution outcome, aggregated into the operation summary.
#[derive(Default)]
struct FileResult {
    relative_path: String,
    modified: bool,
    found: usize,
    replaced: usize,
    unresolved: Vec<String>,
}

/// Execute a `replace` operation, layering global variables with the
/// operation's own definitions.
pub async fn run(op: &ReplaceOp, ctx: &ExecutionContext, global: &ResolvedVars) -> Result<()> {
    let started = Instant::now();

    // Operation-level variables override globals.
    let op_vars = resolve_all(
        &op.variables,
        &ctx.env,
        ResolveOptions {
            interactive: ctx.interactive,
            skip_unresolved: op.skip_unresolved,
        },
    )?;
    let vars = global.overlay(&op_vars);

    let delimiters =
        Delimiters::from_options(op.start_delimiter.as_deref(), op.end_delimiter.as_deref());

    let root = ctx.resolve_path(&op.directory);
    if !root.exists() {
        return Err(CameriereError::execution(
            "replace",
            format!("directory '{}' does not exist", root.display()),
        ));
    }

    let include = build_globset(&op.include)?;
    let exclude = build_globset(&op.exclude)?;
    let files = collect_files(&root, include.as_ref(), exclude.as_ref());
    let scanned = files.len();

    let silent = op.silent;
    let process =
        |path: &PathBuf| -> Result<FileResult> { process_file(path, &root, &vars, &delimiters) };

    let results: Vec<FileResult> = if op.parallel {
        files.par_iter().map(process).collect::<Result<Vec<_>>>()?
    } else {
        files.iter().map(process).collect::<Result<Vec<_>>>()?
    };

    // Aggregate metrics.
    let mut files_modified = 0usize;
    let mut variables_found = 0usize;
    let mut variables_replaced = 0usize;
    let mut modified_files: Vec<String> = Vec::new();
    let mut unresolved: Vec<String> = Vec::new();

    for r in &results {
        variables_found += r.found;
        variables_replaced += r.replaced;
        if r.modified {
            files_modified += 1;
            modified_files.push(r.relative_path.clone());
        }
        for u in &r.unresolved {
            if !unresolved.contains(u) {
                unresolved.push(u.clone());
            }
        }
    }
    modified_files.sort();

    // Unresolved handling.
    if !unresolved.is_empty() {
        if op.skip_unresolved {
            if !silent {
                for name in &unresolved {
                    ui::warn(&format!("unresolved variable '{name}'"));
                }
            }
        } else {
            return Err(CameriereError::execution(
                "replace",
                format!("unresolved variables: {}", unresolved.join(", ")),
            ));
        }
    }

    if !silent && !ctx.quiet {
        println!("Files modified: {files_modified}");
        println!("Variables replaced: {variables_replaced}");
        if !modified_files.is_empty() {
            println!("\nModified files:");
            for f in &modified_files {
                println!("- {f}");
            }
        }
        if ctx.verbose {
            println!(
                "\nfiles scanned: {scanned}, variables found: {variables_found}, \
                 duration: {:.2?}",
                started.elapsed()
            );
        }
    }

    Ok(())
}

/// Read, substitute, and (if changed) rewrite a single file.
fn process_file(
    path: &Path,
    root: &Path,
    vars: &ResolvedVars,
    delimiters: &Delimiters,
) -> Result<FileResult> {
    let relative_path = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");

    let bytes = std::fs::read(path).map_err(|e| {
        CameriereError::execution("replace", format!("could not read '{relative_path}': {e}"))
    })?;

    // Skip non-UTF-8 (binary) files silently.
    let Ok(contents) = String::from_utf8(bytes) else {
        return Ok(FileResult {
            relative_path,
            ..Default::default()
        });
    };

    let result = substitute(&contents, vars, delimiters);
    let modified = result.replacements > 0 && result.output != contents;

    if modified {
        std::fs::write(path, &result.output).map_err(|e| {
            CameriereError::execution("replace", format!("could not write '{relative_path}': {e}"))
        })?;
    }

    Ok(FileResult {
        relative_path,
        modified,
        found: result.found,
        replaced: result.replacements,
        unresolved: result.unresolved,
    })
}

/// Build a [`GlobSet`] from patterns, returning `None` for an empty pattern list.
fn build_globset(patterns: &[String]) -> Result<Option<GlobSet>> {
    if patterns.is_empty() {
        return Ok(None);
    }
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        let glob = Glob::new(pattern).map_err(|e| {
            CameriereError::invalid_config(format!("invalid glob '{pattern}': {e}"))
        })?;
        builder.add(glob);
    }
    let set = builder
        .build()
        .map_err(|e| CameriereError::invalid_config(format!("invalid glob set: {e}")))?;
    Ok(Some(set))
}

/// Recursively collect files under `root` that satisfy the include/exclude sets.
fn collect_files(
    root: &Path,
    include: Option<&GlobSet>,
    exclude: Option<&GlobSet>,
) -> Vec<PathBuf> {
    let mut files = Vec::new();

    for entry in walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let rel = match path.strip_prefix(root) {
            Ok(r) => r.to_string_lossy().replace('\\', "/"),
            Err(_) => continue,
        };

        if let Some(exclude) = exclude {
            if exclude.is_match(&rel) {
                continue;
            }
        }
        if let Some(include) = include {
            if !include.is_match(&rel) {
                continue;
            }
        }
        files.push(path.to_path_buf());
    }

    files
}
