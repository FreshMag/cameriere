# Cameriere

> Declarative project setup and execution workflows, driven by a single YAML file.

Cameriere is a cross-platform Rust CLI that automates developer onboarding and
project scaffolding. It clones repositories, performs variable templating across
files, and runs scripts — all described declaratively in `cameriere.yaml`.

Think of it as a blend of Docker Compose's environment management, a task runner,
a template engine, and a repository bootstrapper.

## Features

- **Declarative workflows** — describe everything in one YAML file.
- **First-class templating** — `${{ variable }}` substitution with custom delimiters.
- **Variable constraints** — validate input with type/range/regex/allowed-set rules.
- **Interactive & non-interactive** — prompts when attached to a TTY, fails fast in CI.
- **Parallelism** — concurrent git clones and parallel file substitution.
- **Polished UX** — colored output, progress bars, and clear, actionable errors.

## Installation

### From source

```bash
cargo install --path .
```

### Prebuilt binaries

Download the binary for your platform from the
[GitHub Releases](https://github.com/owner/cameriere/releases) page.

### Docker

```bash
docker run --rm -v "$(pwd):/workspace" ghcr.io/owner/cameriere run
```

## Quick start

Create a `cameriere.yaml`:

```yaml
version: 1

variables:
  project_name: my-app
  environment:
    constraints:
      allowed: [dev, test, prod]

operations:
  - type: git-clone
    repositories:
      - url: https://github.com/org/service-a.git
        destination: ./service-a

  - type: replace
    directory: .
    include: ["**/*.md", "**/*.yaml"]
    exclude: [".git/**"]

  - type: script
    command: ./bootstrap.sh
```

Run it:

```bash
cameriere run
```

## Configuration

| Field        | Type    | Required | Description                  |
|--------------|---------|----------|------------------------------|
| `version`    | integer | yes      | Schema version (must be `1`) |
| `variables`  | map     | no       | Global variables             |
| `operations` | list    | yes      | Ordered operations           |

Operations execute **sequentially**; each may use internal parallelism.

### Configuration discovery

Resolution order:

1. `--config-file <path>`
2. `./cameriere.yaml`

A `.env` file located alongside the configuration file is loaded automatically.
Precedence: **process environment → `.env` → configuration defaults**.

### Variables

Variables are key/value pairs (string, number, or boolean). They may instead
declare validation constraints and/or a default:

```yaml
variables:
  port:
    default: 8080
    constraints:
      type: number
      min: 1
      max: 65535
  environment:
    constraints:
      allowed: [dev, test, prod]
```

Resolution order, per variable:

1. Explicit operation variables
2. Global configuration variables
3. Environment variables
4. Interactive prompt

Supported constraints: `required`, `regex`, `type` (`string`/`number`), `min`,
`max`, `positive`, `allowed`. Validation runs before execution; interactive
prompts repeat until a valid value is supplied.

## Operations

### `git-clone`

Clones repositories concurrently.

```yaml
- type: git-clone
  concurrency: 4          # default: available parallelism
  force: false            # overwrite existing destinations
  auth:                   # default auth for all repos
    token: ${GITHUB_TOKEN}
  repositories:
    - url: https://github.com/org/service-a.git
      destination: ./service-a
      branch: main
```

Authentication supports `username`/`password` or `token`; values may reference
environment variables with `${VAR}`. Credentials are never printed and are
masked in error output. Existing destinations are skipped unless `force: true`.

### `replace`

Substitutes variables inside files.

```yaml
- type: replace
  directory: .
  variables:
    project_name: my-app
  include: ["**/*.md"]
  exclude: [".git/**"]
  parallel: true
  start_delimiter: "${{"   # default
  end_delimiter: "}}"      # default
  skip_unresolved: false   # leave unknown placeholders in place if true
  silent: false            # suppress warnings/stats if true
```

Whitespace inside delimiters is ignored — `${{name}}` and `${{ name }}` are
equivalent. Binary (non-UTF-8) files are skipped.

### `script`

Runs an external command, streaming stdout/stderr in real time.

```yaml
- type: script
  command: npm
  args: [install]
  cwd: ./frontend
  env:
    NODE_ENV: production
  continue_on_error: false
  stdin: false
```

The merged environment (process + `.env` + resolved variables + `env`) is
injected into the child process. A non-zero exit fails the workflow unless
`continue_on_error: true`.

## CLI

```text
cameriere [OPTIONS] <COMMAND>

Commands:
  run         Execute the workflow defined in the configuration file
  git-clone   Clone one or more repositories
  replace     Replace variables inside files
  script      Run an external command

Global options:
  --config-file <PATH>   Configuration file
  --non-interactive      Disable prompts
  --verbose              Enable verbose logging
  --quiet                Suppress standard output
  --help / --version
```

Each standalone subcommand exposes flags equivalent to its YAML schema, e.g.:

```bash
cameriere git-clone --url https://github.com/org/a.git --destination ./a
cameriere replace --directory . --var project_name=my-app --include "**/*.md"
cameriere script npm -- install
```

CLI arguments always override configuration values.

## Exit codes

| Code | Meaning                  |
|------|--------------------------|
| 0    | Success                  |
| 1    | Generic failure          |
| 2    | Invalid configuration    |
| 3    | Validation failure       |
| 4    | User input error         |
| 5    | Operation execution error|

## Development

```bash
cargo build
cargo test
cargo clippy --all-targets
```

## License

MIT — see [LICENSE](LICENSE).
