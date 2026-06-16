//! Shared execution context passed to every operation.

use std::path::{Path, PathBuf};

use crate::env::EnvMap;

/// Runtime context derived from global CLI flags and the resolved configuration
/// location. Operations read from this to honor interactivity, verbosity, and
/// the merged environment.
#[derive(Debug, Clone)]
pub struct ExecutionContext {
    /// Directory the process was invoked from; relative operation paths resolve
    /// against this.
    pub working_dir: PathBuf,
    /// Directory containing the configuration file (used for `.env` discovery).
    #[allow(dead_code)]
    pub config_dir: PathBuf,
    /// Merged process + `.env` environment.
    pub env: EnvMap,
    /// Whether interactive prompts are permitted.
    pub interactive: bool,
    /// Verbose logging requested.
    pub verbose: bool,
    /// Standard output suppressed.
    pub quiet: bool,
}

impl ExecutionContext {
    /// Resolve a possibly-relative path against the working directory.
    pub fn resolve_path(&self, path: &str) -> PathBuf {
        let p = Path::new(path);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.working_dir.join(p)
        }
    }
}
