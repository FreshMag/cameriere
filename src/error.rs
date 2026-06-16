//! Error types and process exit codes.
//!
//! Every fallible path in the application funnels into [`CameriereError`], which
//! carries enough context to render an actionable, human-readable message and to
//! map onto the documented exit codes.

use std::path::PathBuf;

use thiserror::Error;

/// Process exit codes as defined by the specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ExitCode {
    Success = 0,
    Generic = 1,
    InvalidConfig = 2,
    Validation = 3,
    UserInput = 4,
    Execution = 5,
}

impl ExitCode {
    pub fn code(self) -> i32 {
        self as i32
    }
}

/// The top-level error type for the application.
#[derive(Debug, Error)]
pub enum CameriereError {
    /// No configuration file could be located.
    #[error("configuration file not found")]
    ConfigNotFound { searched: Vec<PathBuf> },

    /// The configuration file exists but could not be parsed or is invalid.
    #[error("invalid configuration: {message}")]
    InvalidConfig { message: String },

    /// A variable failed constraint validation.
    #[error("validation failed for variable '{variable}': {message}")]
    Validation { variable: String, message: String },

    /// A required value could not be obtained from the user / environment.
    #[error("user input error: {message}")]
    UserInput { message: String },

    /// An operation failed during execution.
    #[error("operation '{operation}' failed: {message}")]
    Execution { operation: String, message: String },

    /// Catch-all for unexpected failures.
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

impl CameriereError {
    /// The exit code that should accompany this error.
    pub fn exit_code(&self) -> ExitCode {
        match self {
            CameriereError::ConfigNotFound { .. } => ExitCode::InvalidConfig,
            CameriereError::InvalidConfig { .. } => ExitCode::InvalidConfig,
            CameriereError::Validation { .. } => ExitCode::Validation,
            CameriereError::UserInput { .. } => ExitCode::UserInput,
            CameriereError::Execution { .. } => ExitCode::Execution,
            CameriereError::Other(_) => ExitCode::Generic,
        }
    }

    pub fn invalid_config(message: impl Into<String>) -> Self {
        CameriereError::InvalidConfig {
            message: message.into(),
        }
    }

    pub fn validation(variable: impl Into<String>, message: impl Into<String>) -> Self {
        CameriereError::Validation {
            variable: variable.into(),
            message: message.into(),
        }
    }

    pub fn user_input(message: impl Into<String>) -> Self {
        CameriereError::UserInput {
            message: message.into(),
        }
    }

    pub fn execution(operation: impl Into<String>, message: impl Into<String>) -> Self {
        CameriereError::Execution {
            operation: operation.into(),
            message: message.into(),
        }
    }

    /// Render extra guidance lines that should follow the main error message.
    pub fn help(&self) -> Vec<String> {
        match self {
            CameriereError::ConfigNotFound { searched } => {
                let mut lines = vec!["Searched locations:".to_string()];
                for path in searched {
                    lines.push(format!("- {}", path.display()));
                }
                lines.push(String::new());
                lines.push("Use:".to_string());
                lines.push(String::new());
                lines.push("    cameriere --config-file path/to/file.yaml".to_string());
                lines
            }
            _ => Vec::new(),
        }
    }
}

/// Convenience result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, CameriereError>;
