//! Delimiter-based variable substitution.
//!
//! By default placeholders use `${{ name }}` syntax. Whitespace immediately
//! inside the delimiters is ignored, so `${{name}}` and `${{ name }}` are
//! equivalent. Delimiters are configurable per `replace` operation.

use crate::variables::ResolvedVars;

/// The opening and closing markers that surround a variable name.
#[derive(Debug, Clone)]
pub struct Delimiters {
    pub start: String,
    pub end: String,
}

impl Default for Delimiters {
    fn default() -> Self {
        Delimiters {
            start: "${{".to_string(),
            end: "}}".to_string(),
        }
    }
}

impl Delimiters {
    /// Build delimiters, falling back to the defaults for any unset side.
    pub fn from_options(start: Option<&str>, end: Option<&str>) -> Self {
        let default = Delimiters::default();
        Delimiters {
            start: start.map(str::to_string).unwrap_or(default.start),
            end: end.map(str::to_string).unwrap_or(default.end),
        }
    }
}

/// The outcome of substituting variables into a single piece of text.
#[derive(Debug, Default)]
pub struct SubstitutionResult {
    pub output: String,
    /// Number of placeholders successfully replaced.
    pub replacements: usize,
    /// Number of placeholders encountered (resolved or not).
    pub found: usize,
    /// Names of placeholders that had no matching variable.
    pub unresolved: Vec<String>,
}

/// Substitute every placeholder in `input` using `vars`.
///
/// Placeholders with no matching variable are left untouched and reported via
/// [`SubstitutionResult::unresolved`]; the caller decides whether that is an
/// error.
pub fn substitute(input: &str, vars: &ResolvedVars, delim: &Delimiters) -> SubstitutionResult {
    let mut result = SubstitutionResult::default();
    // Reasonable preallocation; output is usually close to the input size.
    result.output.reserve(input.len());

    let mut rest = input;

    while let Some(start_idx) = rest.find(&delim.start) {
        // Emit everything before the opening delimiter verbatim.
        result.output.push_str(&rest[..start_idx]);

        let after_start = &rest[start_idx + delim.start.len()..];
        let Some(end_idx) = after_start.find(&delim.end) else {
            // No closing delimiter: the remainder is literal text.
            result.output.push_str(&rest[start_idx..]);
            rest = "";
            break;
        };

        let raw_name = &after_start[..end_idx];
        let name = raw_name.trim();
        result.found += 1;

        match vars.get(name) {
            Some(value) => {
                result.output.push_str(value);
                result.replacements += 1;
            }
            None => {
                // Leave the placeholder intact, exactly as written.
                result.output.push_str(&delim.start);
                result.output.push_str(raw_name);
                result.output.push_str(&delim.end);
                if !result.unresolved.iter().any(|u| u == name) {
                    result.unresolved.push(name.to_string());
                }
            }
        }

        rest = &after_start[end_idx + delim.end.len()..];
    }

    result.output.push_str(rest);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> ResolvedVars {
        let mut v = ResolvedVars::new();
        v.insert("project_name", "my-app");
        v.insert("port", "8080");
        v
    }

    #[test]
    fn replaces_with_and_without_whitespace() {
        let d = Delimiters::default();
        assert_eq!(
            substitute("a ${{ project_name }} b", &vars(), &d).output,
            "a my-app b"
        );
        assert_eq!(
            substitute("a ${{project_name}} b", &vars(), &d).output,
            "a my-app b"
        );
    }

    #[test]
    fn leaves_unresolved_intact() {
        let d = Delimiters::default();
        let r = substitute("${{ missing }}", &vars(), &d);
        assert_eq!(r.output, "${{ missing }}");
        assert_eq!(r.unresolved, vec!["missing".to_string()]);
        assert_eq!(r.replacements, 0);
    }

    #[test]
    fn custom_delimiters() {
        let d = Delimiters::from_options(Some("<<"), Some(">>"));
        assert_eq!(
            substitute("<< project_name >>", &vars(), &d).output,
            "my-app"
        );
    }

    #[test]
    fn counts_multiple() {
        let d = Delimiters::default();
        let r = substitute("${{port}}:${{port}}", &vars(), &d);
        assert_eq!(r.output, "8080:8080");
        assert_eq!(r.replacements, 2);
        assert_eq!(r.found, 2);
    }
}
