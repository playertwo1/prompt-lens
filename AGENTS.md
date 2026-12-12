# PromptLens Contributor & Agent Guide

This workspace contains three Rust crates (edition 2024):

- `crates/promptlens-core` — portable core logic (context gathering, prompts, providers, fallback, storage).
- `crates/promptlens-platform` — OS integrations (portable traits/helpers plus Windows-only tray, hotkey, paste-back, and credential bindings).
- `crates/promptlens-app` — Windows GPUI desktop application (depends on Win32 crates and requires a Windows MSVC host to compile).

## Local Hook Setup

Install the local `pre-commit` hooks once after cloning:

```bash
pre-commit install
```

Run all configured hooks manually across the repository:

```bash
pre-commit run --all-files
```

Both hooks run in strict mode (`cargo-fmt` and `cargo-clippy`) and fail with a non-zero exit code on any formatting or lint violation. Do not bypass hooks with `--no-verify`.

## Verification Commands

### Formatting (all platforms)

Formatting is pinned in `rustfmt.toml` (`edition = "2024"`, `style_edition = "2024"`, `max_width = 100`, `newline_style = "Unix"`):

```bash
cargo fmt --all -- --check
```

To skip the one-time baseline formatting commit in `git blame`, configure:

```bash
git config blame.ignoreRevsFile .git-blame-ignore-revs
```

### Full Workspace Checks (Windows MSVC host)

Run the full Clippy lint suite and tests across all three crates:

```bash
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

### Portable Crate Checks (Linux / macOS hosts)

Because `promptlens-app` depends unconditionally on Windows-only Win32 crates, non-Windows hosts should verify the portable crates directly:

```bash
cargo clippy -p promptlens-core -p promptlens-platform --all-targets --locked -- -D warnings
cargo test -p promptlens-core -p promptlens-platform --locked
```

## Lint Hygiene Rules

- Workspace lints are configured centrally in `[workspace.lints]` in `Cargo.toml` and inherited via `[lints] workspace = true` in every crate manifest.
- Do not add crate-wide `#![allow(...)]` suppressions. If an intentional stub requires suppression, use a narrow item-level `#[expect(..., reason = "...")]` attribute.
- Keep `Cargo.lock` unchanged unless dependencies are intentionally added or updated.
