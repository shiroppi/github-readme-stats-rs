# Rust posture

This file is authoritative for this repo: every agent working here reads it
before running a verification step, and it takes precedence over any default
a skill would otherwise assume. Keep it short enough to read in full.

## Detected facts

| Fact | Value | Source |
|---|---|---|
| Edition | 2024 | `[workspace.package].edition` |
| MSRV | 1.85 | `[workspace.package].rust-version` |
| Async runtime | tokio | `[workspace.dependencies]` |
| `no_std` | no — std is linked | library & binary crate roots |
| Unsafe policy | forbidden | `unsafe_code = "forbid"` in `[workspace.lints.rust]` and `#![forbid(unsafe_code)]` |

## Commands

```bash
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --check -- <files>
```

`--all-features` is meaningful: no — crate features do not alter the public API
or enable extra targets; the default workspace build covers both crates.

Tooling: `cargo audit` — recommended in CI. `cargo hack --feature-powerset check`
— not needed for the current single feature set. `cargo udeps` — optional.
`cargo miri test` — not applicable (`unsafe_code = "forbid"`).

## Posture

- Workspace layout: flat Cargo workspace under `crates/` (`github-readme-stats`
  library crate + `github-readme-stats-server` binary crate).
- Unsafe code is strictly forbidden (`unsafe_code = "forbid"`).
- `clippy::unwrap_used` and `clippy::expect_used` are `deny` in production
  code; `clippy.toml` enables `allow-unwrap-in-tests`, `allow-expect-in-tests`,
  and `allow-print-in-tests`.
- `clippy::fn_params_excessive_bools` and `clippy::struct_excessive_bools` are
  configured with `max-fn-params-bools = 0` so mode choices use enums or
  strongly-typed structs instead of raw `bool` parameters.
- Library crate `github-readme-stats` enables `missing_docs = "warn"`,
  `clippy::missing_errors_doc = "warn"`, `clippy::missing_panics_doc = "warn"`,
  `clippy::exhaustive_enums = "warn"`, `clippy::print_stdout = "warn"`, and
  `clippy::print_stderr = "warn"`.
- Parity rule: do not fix JS quirks during the port; preserve observable JS
  behavior per `PARITY-CONTRACT.md` and log improvements as follow-ups.
