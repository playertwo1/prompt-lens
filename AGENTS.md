# Agent & Contributor Guide — PromptLens

Instructions for developers and coding agents working in `playertwo1/prompt-lens`.

## Workspace Overview

This repository uses a three-crate Rust 2024 Cargo workspace pinned via `rust-toolchain.toml`:

- `crates/promptlens-core` — portable core logic (context collection, prompt construction, providers, fallback logic, and local storage). Windows-specific dependencies are gated behind `#[cfg(windows)]`.
- `crates/promptlens-platform` — OS integrations (system tray, global hotkeys, clipboard/paste integration, and Windows Credential Manager support). Windows-specific dependencies are gated behind `#[cfg(windows)]`.
- `crates/promptlens-app` — Windows desktop UI binary (`promptlens`, GPUI) with Windows resource embedding in `build.rs`, so full workspace builds and tests require Windows.

Always pass `--locked` to Cargo commands so local runs use the exact dependency graph recorded in `Cargo.lock`, matching `.github/workflows/ci.yml` and `.github/workflows/lint.yml`.

## Local Verification Commands (CI Parity)

### Linux / macOS (`linux-core-check` & `linux-lint`)

Scope commands to the portable crates (`promptlens-core` and `promptlens-platform`):

```bash
cargo fmt --all -- --check
cargo clippy -p promptlens-core -p promptlens-platform --all-targets --locked -- -D warnings
cargo test -p promptlens-core -p promptlens-platform --locked
cargo test -p promptlens-core --examples --locked
cargo run --locked -p promptlens-core --example avaliar
```

### Windows (`windows-test`, `windows-release-build` & `windows-lint`)

Run the full workspace checks, unit tests, offline evaluation check, and release build:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test -p promptlens-core --examples --locked
cargo run --locked -p promptlens-core --example avaliar
cargo build --workspace --locked
cargo build --release --locked
```

## Pre-commit Hooks

Install and enable the local Rust formatting and Clippy hooks configured in `.pre-commit-config.yaml`:

```bash
pip install pre-commit
pre-commit install
```

Run all hooks manually against the repository:

```bash
pre-commit run --all-files
```

## Local Windows Release Packaging

To build and package the Windows x64 ZIP, standalone EXE, and `SHA256SUMS.txt` offline:

```powershell
cargo build --release --locked
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\package-windows.ps1
```

Before tagging a release (`vX.Y.Z`), ensure the tag matches `[workspace.package] version` in `Cargo.toml` (`scripts/install-local.ps1` reads the version dynamically from `promptlens.exe` / `Cargo.toml`).

## Notes

- The `avaliar` example (`crates/promptlens-core/examples/avaliar.rs`) runs completely offline with synthetic test cases and requires no network access or API keys.
- CI runs `linux-core-check`, `windows-test`, and `windows-release-build` in parallel on pushes to `main` and pull requests targeting `main`, cancelling superseded in-progress pull request runs for the same ref.
