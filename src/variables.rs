//! Variable resolution and constraint validation.
//!
//! A variable's value is resolved from the first available source, in priority
//! order:
//!
//! 1. Explicit operation variables (the per-operation definition)
//! 2. Global configuration variables
//! 3. Environment variables
//! 4. Interactive prompt
//!
//! Whatever value is obtained is validated against the variable's constraints
//! before it is accepted. In interactive mode the prompt repeats until a valid
//! value is supplied.

use indexmap::IndexMap;
use inquire::validator::Validation;
use inquire::{Select, Text};

use crate::config::{Constraints, ValueType, VarValue, VariableDef, VariableSpec};
use crate::env::EnvMap;
use crate::error::{CameriereError, Result};

/// The set of fully resolved variables, ready for substitution.
#[derive(Debug, Clone, Default)]
pub struct ResolvedVars {
    values: IndexMap<String, String>,
}

impl ResolvedVars {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.values.insert(key.into(), value.into());
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &String)> {
        self.values.iter()
    }

    /// Overlay `other` on top of `self`, with `other` taking precedence.
    pub fn overlay(&self, other: &ResolvedVars) -> ResolvedVars {
        let mut merged = self.clone();
        for (k, v) in other.iter() {
            merged.values.insert(k.clone(), v.clone());
        }
        merged
    }
}

/// Decoupled options controlling how unresolved variables are treated.
#[derive(Debug, Clone, Copy)]
pub struct ResolveOptions {
    /// Whether interactive prompting is permitted.
    pub interactive: bool,
    /// When true, variables that cannot be resolved are silently skipped
    /// instead of producing an error.
    pub skip_unresolved: bool,
}

/// Resolve a collection of variable definitions into concrete string values.
///
/// `defs` should already be the effective, merged set for the call site (e.g.
/// global variables overlaid with operation-level variables).
pub fn resolve_all(
    defs: &IndexMap<String, VariableDef>,
    env: &EnvMap,
    opts: ResolveOptions,
) -> Result<ResolvedVars> {
    let mut resolved = ResolvedVars::new();

    for (name, def) in defs {
        let (spec, literal) = split_def(def);
        let constraints = spec.and_then(|s| s.constraints.as_ref());

        // 1 & 2: an explicit value carried by the definition itself.
        if let Some(value) = literal {
            validate_value(name, &value, constraints)?;
            resolved.insert(name.clone(), value);
            continue;
        }

        // 3: environment variable of the same name.
        if let Some(value) = env.get(name) {
            let value = value.to_string();
            validate_value(name, &value, constraints)?;
            resolved.insert(name.clone(), value);
            continue;
        }

        // A default acts as a fallback before prompting.
        let default = spec
            .and_then(|s| s.default.as_ref())
            .map(VarValue::as_substitution_string);

        // 4: interactive prompt.
        if opts.interactive {
            let value = prompt_for(name, spec, default.as_deref())?;
            resolved.insert(name.clone(), value);
            continue;
        }

        // Non-interactive fallback to a default if one exists.
        if let Some(value) = default {
            validate_value(name, &value, constraints)?;
            resolved.insert(name.clone(), value);
            continue;
        }

        // Nothing resolved it.
        if opts.skip_unresolved {
            tracing::warn!("unresolved variable '{name}'");
            continue;
        }

        return Err(CameriereError::user_input(format!(
            "variable '{name}' could not be resolved (no value, environment \
             variable, or default; run interactively to provide one)"
        )));
    }

    Ok(resolved)
}

/// Decompose a definition into its optional spec and any directly-carried value.
fn split_def(def: &VariableDef) -> (Option<&VariableSpec>, Option<String>) {
    match def {
        VariableDef::Literal(v) => (None, Some(v.as_substitution_string())),
        VariableDef::Spec(spec) => {
            let literal = spec.value.as_ref().map(VarValue::as_substitution_string);
            (Some(spec.as_ref()), literal)
        }
    }
}

/// Interactively prompt for a value, repeating until constraints are satisfied.
fn prompt_for(name: &str, spec: Option<&VariableSpec>, default: Option<&str>) -> Result<String> {
    let constraints = spec.and_then(|s| s.constraints.as_ref());
    let message = spec
        .and_then(|s| s.prompt.clone())
        .unwrap_or_else(|| format!("{name}:"));

    // A constrained set of allowed values becomes a selection menu.
    if let Some(allowed) = constraints.and_then(|c| c.allowed.as_ref()) {
        if !allowed.is_empty() {
            let selection = Select::new(&message, allowed.clone())
                .prompt()
                .map_err(|e| CameriereError::user_input(e.to_string()))?;
            return Ok(selection);
        }
    }

    let owned_constraints = constraints.cloned();
    let validator =
        move |input: &str| -> std::result::Result<Validation, inquire::CustomUserError> {
            match validate_against(input, owned_constraints.as_ref()) {
                Ok(()) => Ok(Validation::Valid),
                Err(message) => Ok(Validation::Invalid(message.into())),
            }
        };

    let mut text = Text::new(&message).with_validator(validator);
    if let Some(default) = default {
        text = text.with_default(default);
    }

    text.prompt()
        .map_err(|e| CameriereError::user_input(e.to_string()))
}

/// Validate a value, mapping a failure into a [`CameriereError::Validation`].
pub fn validate_value(name: &str, value: &str, constraints: Option<&Constraints>) -> Result<()> {
    validate_against(value, constraints)
        .map_err(|message| CameriereError::validation(name, message))
}

/// Core constraint check. Returns a human-readable message on failure.
fn validate_against(
    value: &str,
    constraints: Option<&Constraints>,
) -> std::result::Result<(), String> {
    let Some(c) = constraints else {
        return Ok(());
    };

    if c.required && value.trim().is_empty() {
        return Err("value is required".to_string());
    }

    // An empty, non-required value skips the remaining checks.
    if value.is_empty() && !c.required {
        return Ok(());
    }

    let numeric = value.trim().parse::<f64>().ok();

    if matches!(c.value_type, Some(ValueType::Number)) && numeric.is_none() {
        return Err(format!("'{value}' is not a valid number"));
    }

    if let Some(min) = c.min {
        match numeric {
            Some(n) if n < min => return Err(format!("value must be >= {min}")),
            None => return Err(format!("'{value}' is not numeric (min {min})")),
            _ => {}
        }
    }

    if let Some(max) = c.max {
        match numeric {
            Some(n) if n > max => return Err(format!("value must be <= {max}")),
            None => return Err(format!("'{value}' is not numeric (max {max})")),
            _ => {}
        }
    }

    if c.positive {
        match numeric {
            Some(n) if n <= 0.0 => return Err("value must be > 0".to_string()),
            None => return Err(format!("'{value}' is not numeric (must be > 0)")),
            _ => {}
        }
    }

    if let Some(pattern) = &c.regex {
        let re = regex::Regex::new(pattern)
            .map_err(|e| format!("invalid regex constraint '{pattern}': {e}"))?;
        if !re.is_match(value) {
            return Err(format!("value must match pattern /{pattern}/"));
        }
    }

    if let Some(allowed) = &c.allowed {
        if !allowed.iter().any(|a| a == value) {
            return Err(format!("value must be one of: {}", allowed.join(", ")));
        }
    }

    Ok(())
}
