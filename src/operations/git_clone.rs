//! The `git-clone` operation.
//!
//! Repositories are cloned concurrently with a bounded thread pool. Each clone
//! gets its own progress bar, and a summary is printed once all clones settle.
//! Credentials are taken from the configuration (with `${VAR}` env expansion)
//! and are never printed.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use git2::build::RepoBuilder;
use git2::{Cred, FetchOptions, RemoteCallbacks};
use indicatif::{MultiProgress, ProgressBar};
use tokio::sync::Semaphore;

use crate::config::{Auth, GitCloneOp, Repository};
use crate::context::ExecutionContext;
use crate::error::{CameriereError, Result};
use crate::ui;

/// Resolved, env-expanded credentials for a single repository.
#[derive(Clone, Default)]
struct ResolvedAuth {
    username: Option<String>,
    password: Option<String>,
    token: Option<String>,
}

impl ResolvedAuth {
    fn resolve(env: &crate::env::EnvMap, auth: Option<&Auth>) -> Self {
        let Some(auth) = auth else {
            return ResolvedAuth::default();
        };
        let expand =
            |v: &Option<String>| v.as_ref().map(|s| env.expand(s)).filter(|s| !s.is_empty());
        ResolvedAuth {
            username: expand(&auth.username),
            password: expand(&auth.password),
            token: expand(&auth.token),
        }
    }

    fn is_set(&self) -> bool {
        self.username.is_some() || self.password.is_some() || self.token.is_some()
    }
}

/// The outcome of a single clone attempt.
enum Outcome {
    Cloned,
    Skipped,
    Failed(String),
}

/// Execute a `git-clone` operation.
pub async fn run(op: &GitCloneOp, ctx: &ExecutionContext) -> Result<()> {
    if op.repositories.is_empty() {
        return Ok(());
    }

    let concurrency = op
        .concurrency
        .filter(|c| *c > 0)
        .or_else(|| std::thread::available_parallelism().ok().map(|n| n.get()))
        .unwrap_or(4)
        .min(op.repositories.len());

    let semaphore = Arc::new(Semaphore::new(concurrency));
    let multi = Arc::new(MultiProgress::new());
    let show_progress = !ctx.quiet && ui::stdout_is_tty();

    let cloned = Arc::new(AtomicUsize::new(0));
    let skipped = Arc::new(AtomicUsize::new(0));
    let failed = Arc::new(AtomicUsize::new(0));

    let mut handles = Vec::with_capacity(op.repositories.len());

    for repo in &op.repositories {
        let url = repo.url.clone();
        let destination = destination_for(repo, ctx);
        let force = repo.force.unwrap_or(op.force);
        let branch = repo.branch.clone();
        let auth = ResolvedAuth::resolve(&ctx.env, repo.auth.as_ref().or(op.auth.as_ref()));

        let semaphore = Arc::clone(&semaphore);
        let multi = Arc::clone(&multi);
        let cloned = Arc::clone(&cloned);
        let skipped = Arc::clone(&skipped);
        let failed = Arc::clone(&failed);

        let handle = tokio::spawn(async move {
            let _permit = semaphore.acquire().await.expect("semaphore not closed");

            let bar = if show_progress {
                let pb = multi.add(ui::task_bar(&short_name(&url)));
                pb.enable_steady_tick(std::time::Duration::from_millis(100));
                Some(pb)
            } else {
                None
            };

            if let Some(pb) = &bar {
                pb.set_message("starting…");
            }

            let clone_url = url.clone();
            let clone_dest = destination.clone();
            let progress_bar = bar.clone();
            let outcome = tokio::task::spawn_blocking(move || {
                clone_repository(
                    &clone_url,
                    &clone_dest,
                    force,
                    branch.as_deref(),
                    &auth,
                    progress_bar,
                )
            })
            .await
            .unwrap_or_else(|e| Outcome::Failed(format!("task panicked: {e}")));

            match &outcome {
                Outcome::Cloned => {
                    cloned.fetch_add(1, Ordering::Relaxed);
                    finish_bar(bar.as_ref(), format!("{} cloned", short_name(&url)), false);
                }
                Outcome::Skipped => {
                    skipped.fetch_add(1, Ordering::Relaxed);
                    finish_bar(
                        bar.as_ref(),
                        format!("{} already exists, skipped", short_name(&url)),
                        false,
                    );
                }
                Outcome::Failed(msg) => {
                    failed.fetch_add(1, Ordering::Relaxed);
                    finish_bar(
                        bar.as_ref(),
                        format!("{} failed: {msg}", short_name(&url)),
                        true,
                    );
                }
            }
        });

        handles.push(handle);
    }

    for handle in handles {
        let _ = handle.await;
    }

    let cloned = cloned.load(Ordering::Relaxed);
    let skipped = skipped.load(Ordering::Relaxed);
    let failed = failed.load(Ordering::Relaxed);

    if !ctx.quiet {
        println!();
        ui::success(&format!("{cloned} repositories cloned"));
        if skipped > 0 {
            ui::success(&format!("{skipped} repositories skipped (already present)"));
        }
        if failed > 0 {
            ui::failure(&format!("{failed} repositories failed"));
        }
    }

    if failed > 0 {
        return Err(CameriereError::execution(
            "git-clone",
            format!("{failed} repository/repositories failed to clone"),
        ));
    }

    Ok(())
}

fn finish_bar(bar: Option<&ProgressBar>, message: String, _is_error: bool) {
    if let Some(pb) = bar {
        pb.finish_with_message(message);
    }
}

/// Determine the destination directory for a repository.
fn destination_for(repo: &Repository, ctx: &ExecutionContext) -> PathBuf {
    match &repo.destination {
        Some(dest) => ctx.resolve_path(dest),
        None => ctx.resolve_path(&short_name(&repo.url)),
    }
}

/// Derive a short, filesystem-friendly name from a clone URL.
fn short_name(url: &str) -> String {
    let trimmed = url.trim_end_matches('/');
    let last = trimmed.rsplit(['/', ':']).next().unwrap_or(trimmed);
    last.strip_suffix(".git").unwrap_or(last).to_string()
}

/// Perform the actual (blocking) clone.
fn clone_repository(
    url: &str,
    destination: &std::path::Path,
    force: bool,
    branch: Option<&str>,
    auth: &ResolvedAuth,
    bar: Option<ProgressBar>,
) -> Outcome {
    if destination.exists() {
        if !force {
            return Outcome::Skipped;
        }
        if let Err(e) = std::fs::remove_dir_all(destination) {
            return Outcome::Failed(format!("could not overwrite destination: {e}"));
        }
    }

    let mut callbacks = RemoteCallbacks::new();

    if auth.is_set() {
        let auth = auth.clone();
        let mut attempts = 0;
        callbacks.credentials(move |_url, username_from_url, _allowed| {
            attempts += 1;
            if attempts > 3 {
                return Err(git2::Error::from_str("authentication failed"));
            }
            if let Some(token) = &auth.token {
                // GitHub and most hosts accept the token as the username.
                return Cred::userpass_plaintext(token, "");
            }
            let username = auth
                .username
                .clone()
                .or_else(|| username_from_url.map(str::to_string))
                .unwrap_or_default();
            let password = auth.password.clone().unwrap_or_default();
            Cred::userpass_plaintext(&username, &password)
        });
    }

    if let Some(pb) = bar.clone() {
        callbacks.transfer_progress(move |stats| {
            let received = stats.received_objects();
            let total = stats.total_objects();
            if total > 0 {
                pb.set_message(format!("{received}/{total} objects"));
            }
            true
        });
    }

    let mut fetch_options = FetchOptions::new();
    fetch_options.remote_callbacks(callbacks);

    let mut builder = RepoBuilder::new();
    builder.fetch_options(fetch_options);
    if let Some(branch) = branch {
        builder.branch(branch);
    }

    match builder.clone(url, destination) {
        Ok(_) => Outcome::Cloned,
        Err(e) => Outcome::Failed(sanitize_error(e.message())),
    }
}

/// Strip anything that looks like an inline credential from an error message.
fn sanitize_error(message: &str) -> String {
    // Remove `user:pass@` segments from any URL in the message.
    let re = regex::Regex::new(r"//[^/@\s]+@").unwrap();
    re.replace_all(message, "//***@").into_owned()
}
