//! Environment variable handling.
//!
//! A `.env` file located next to the configuration file is loaded and merged
//! with the process environment. Precedence, from highest to lowest:
//!
//! 1. Process environment variables
//! 2. `.env`
//! 3. Configuration defaults (handled by the variable resolver, not here)

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;

/// A merged view of the process environment and a `.env` file.
#[derive(Debug, Clone, Default)]
pub struct EnvMap {
    vars: HashMap<String, String>,
}

impl EnvMap {
    /// Build the environment map for a configuration located at `config_path`.
    ///
    /// The `.env` file is looked up in the same directory as the configuration
    /// file. Missing `.env` files are not an error.
    pub fn load_for_config(config_path: &Path) -> Self {
        let mut vars = HashMap::new();

        if let Some(dir) = config_path.parent() {
            let env_path = dir.join(".env");
            if env_path.is_file() {
                if let Ok(iter) = dotenvy::from_path_iter(&env_path) {
                    for item in iter.flatten() {
                        let (key, value) = item;
                        vars.insert(key, value);
                    }
                }
            }
        }

        // Process environment overrides anything loaded from `.env`.
        for (key, value) in std::env::vars() {
            vars.insert(key, value);
        }

        EnvMap { vars }
    }

    /// Look up a single variable.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.vars.get(key).map(String::as_str)
    }

    /// Iterate over every key/value pair (for child process injection).
    pub fn iter(&self) -> impl Iterator<Item = (&String, &String)> {
        self.vars.iter()
    }

    /// Expand `${VAR}` references in `input` against this environment.
    ///
    /// Unknown variables expand to an empty string, mirroring shell semantics.
    pub fn expand(&self, input: &str) -> String {
        let re = env_ref_regex();
        re.replace_all(input, |caps: &regex::Captures| {
            let name = &caps[1];
            self.get(name).unwrap_or("").to_string()
        })
        .into_owned()
    }
}

fn env_ref_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}").unwrap())
}
