//! Configuration schema, discovery, and loading.
//!
//! The schema mirrors the YAML structure documented in the specification. Serde
//! drives deserialization; this module additionally handles locating the file on
//! disk and producing actionable errors when it cannot be parsed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::error::{CameriereError, Result};

/// Default configuration file name searched in the working directory.
pub const DEFAULT_CONFIG_NAME: &str = "cameriere.yaml";

/// Root configuration document.
#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    /// Schema version. Only `1` is currently supported.
    pub version: u32,

    /// Global variables available to every operation.
    #[serde(default)]
    pub variables: IndexMap<String, VariableDef>,

    /// Ordered list of operations executed sequentially.
    #[serde(default)]
    pub operations: Vec<Operation>,
}

impl Config {
    /// Parse a configuration document from a YAML string.
    pub fn from_yaml(yaml: &str) -> Result<Self> {
        let config: Config = serde_yaml::from_str(yaml)
            .map_err(|e| CameriereError::invalid_config(e.to_string()))?;
        config.validate_shape()?;
        Ok(config)
    }

    /// Load and parse a configuration document from a file path.
    pub fn load(path: &Path) -> Result<Self> {
        let contents = std::fs::read_to_string(path).map_err(|e| {
            CameriereError::invalid_config(format!("could not read '{}': {e}", path.display()))
        })?;
        Self::from_yaml(&contents)
    }

    /// Structural validation that goes beyond what serde can express.
    fn validate_shape(&self) -> Result<()> {
        if self.version != 1 {
            return Err(CameriereError::invalid_config(format!(
                "unsupported configuration version {}; only version 1 is supported",
                self.version
            )));
        }
        Ok(())
    }
}

/// Locate a configuration file following the documented resolution order.
///
/// 1. An explicit `--config-file` path.
/// 2. `./cameriere.yaml` in the working directory.
pub fn discover(explicit: Option<&Path>, cwd: &Path) -> Result<PathBuf> {
    if let Some(path) = explicit {
        if path.is_file() {
            return Ok(path.to_path_buf());
        }
        return Err(CameriereError::ConfigNotFound {
            searched: vec![path.to_path_buf()],
        });
    }

    let default = cwd.join(DEFAULT_CONFIG_NAME);
    if default.is_file() {
        return Ok(default);
    }

    Err(CameriereError::ConfigNotFound {
        searched: vec![default],
    })
}

// ---------------------------------------------------------------------------
// Variables
// ---------------------------------------------------------------------------

/// A variable definition: either a fixed literal value or a richer spec carrying
/// a default value and/or validation constraints.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum VariableDef {
    /// A bare literal, e.g. `project_name: example`.
    Literal(VarValue),
    /// A structured definition with constraints and/or a default.
    Spec(Box<VariableSpec>),
}

/// A primitive variable value. All values stringify during substitution.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum VarValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
}

impl VarValue {
    /// Render the value as the string used during substitution.
    pub fn as_substitution_string(&self) -> String {
        match self {
            VarValue::Bool(b) => b.to_string(),
            VarValue::Int(i) => i.to_string(),
            VarValue::Float(f) => f.to_string(),
            VarValue::String(s) => s.clone(),
        }
    }
}

/// A structured variable definition.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VariableSpec {
    /// An explicit value. When present the variable is considered resolved.
    #[serde(default)]
    pub value: Option<VarValue>,
    /// A default used when no other source resolves the variable.
    #[serde(default)]
    pub default: Option<VarValue>,
    /// Custom prompt text shown in interactive mode.
    #[serde(default)]
    pub prompt: Option<String>,
    /// Validation constraints.
    #[serde(default)]
    pub constraints: Option<Constraints>,
}

/// Validation constraints applied to a variable value.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Constraints {
    /// Value cannot be empty.
    #[serde(default)]
    pub required: bool,
    /// Value must match this regular expression.
    #[serde(default)]
    pub regex: Option<String>,
    /// Required value type.
    #[serde(default, rename = "type")]
    pub value_type: Option<ValueType>,
    /// Minimum numeric value (inclusive).
    #[serde(default)]
    pub min: Option<f64>,
    /// Maximum numeric value (inclusive).
    #[serde(default)]
    pub max: Option<f64>,
    /// Value must be strictly greater than zero.
    #[serde(default)]
    pub positive: bool,
    /// Value must belong to this set.
    #[serde(default)]
    pub allowed: Option<Vec<String>>,
}

/// The type a value must conform to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValueType {
    String,
    Number,
}

// ---------------------------------------------------------------------------
// Operations
// ---------------------------------------------------------------------------

/// A single workflow operation.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Operation {
    GitClone(GitCloneOp),
    Replace(ReplaceOp),
    Script(ScriptOp),
}

impl Operation {
    /// A human-facing label for logging and summaries.
    pub fn display_name(&self) -> String {
        let (explicit, kind) = match self {
            Operation::GitClone(op) => (op.name.as_deref(), "git-clone"),
            Operation::Replace(op) => (op.name.as_deref(), "replace"),
            Operation::Script(op) => (op.name.as_deref(), "script"),
        };
        explicit
            .map(str::to_string)
            .unwrap_or_else(|| kind.to_string())
    }
}

/// `git-clone` operation: clone one or more repositories concurrently.
#[derive(Debug, Clone, Deserialize)]
pub struct GitCloneOp {
    #[serde(default)]
    pub name: Option<String>,
    pub repositories: Vec<Repository>,
    /// Default authentication applied to every repository lacking its own.
    #[serde(default)]
    pub auth: Option<Auth>,
    /// Maximum number of concurrent clones. Defaults to available parallelism.
    #[serde(default)]
    pub concurrency: Option<usize>,
    /// Overwrite existing destinations.
    #[serde(default)]
    pub force: bool,
}

/// A repository to clone.
#[derive(Debug, Clone, Deserialize)]
pub struct Repository {
    pub url: String,
    #[serde(default)]
    pub destination: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub auth: Option<Auth>,
    /// Per-repository force override.
    #[serde(default)]
    pub force: Option<bool>,
}

/// Git authentication. Field values may reference environment variables using
/// `${VAR}` syntax, which is expanded at execution time.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Auth {
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
}

/// `replace` operation: substitute variables inside files.
#[derive(Debug, Clone, Deserialize)]
pub struct ReplaceOp {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default = "default_directory")]
    pub directory: String,
    #[serde(default)]
    pub variables: IndexMap<String, VariableDef>,
    #[serde(default)]
    pub include: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default = "default_true")]
    pub parallel: bool,
    #[serde(default)]
    pub start_delimiter: Option<String>,
    #[serde(default)]
    pub end_delimiter: Option<String>,
    #[serde(default)]
    pub skip_unresolved: bool,
    #[serde(default)]
    pub silent: bool,
}

/// `script` operation: execute an external command.
#[derive(Debug, Clone, Deserialize)]
pub struct ScriptOp {
    #[serde(default)]
    pub name: Option<String>,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Working directory for the child process.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Additional environment variables for the child process.
    #[serde(default)]
    pub env: HashMap<String, String>,
    /// Continue the workflow even if the command exits non-zero.
    #[serde(default)]
    pub continue_on_error: bool,
    /// Attach the parent's stdin to the child process.
    #[serde(default)]
    pub stdin: bool,
}

fn default_directory() -> String {
    ".".to_string()
}

fn default_true() -> bool {
    true
}
