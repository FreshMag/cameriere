//! Terminal output helpers: colored status lines and progress bars.
//!
//! Coloring is applied only when the relevant stream is a terminal, so piped
//! or redirected output stays clean.

use std::io::IsTerminal;

use indicatif::{ProgressBar, ProgressStyle};
use owo_colors::OwoColorize;

/// Whether stdout is an interactive terminal.
pub fn stdout_is_tty() -> bool {
    std::io::stdout().is_terminal()
}

/// Whether stderr is an interactive terminal.
pub fn stderr_is_tty() -> bool {
    std::io::stderr().is_terminal()
}

/// Print a success line (green check) to stdout.
pub fn success(message: &str) {
    if stdout_is_tty() {
        println!("{} {message}", "✓".green().bold());
    } else {
        println!("[ok] {message}");
    }
}

/// Print a failure line (red cross) to stdout.
pub fn failure(message: &str) {
    if stdout_is_tty() {
        println!("{} {message}", "✗".red().bold());
    } else {
        println!("[fail] {message}");
    }
}

/// Print a warning line to stderr.
pub fn warn(message: &str) {
    if stderr_is_tty() {
        eprintln!("{} {message}", "warning:".yellow().bold());
    } else {
        eprintln!("warning: {message}");
    }
}

/// Print an informational heading to stdout.
pub fn heading(message: &str) {
    if stdout_is_tty() {
        println!("{}", message.bold().cyan());
    } else {
        println!("{message}");
    }
}

/// Print a fatal error block to stderr, with optional help lines.
pub fn error_block(message: &str, help: &[String]) {
    if stderr_is_tty() {
        eprintln!("{} {message}", "Error:".red().bold());
    } else {
        eprintln!("Error: {message}");
    }
    for line in help {
        eprintln!("{line}");
    }
}

/// A per-task progress bar used within multi-progress displays.
pub fn task_bar(prefix: &str) -> ProgressBar {
    let pb = ProgressBar::new_spinner();
    pb.set_style(
        ProgressStyle::with_template("{spinner:.cyan} {prefix:.bold} {wide_msg}")
            .unwrap_or_else(|_| ProgressStyle::default_spinner()),
    );
    pb.set_prefix(prefix.to_string());
    pb
}
