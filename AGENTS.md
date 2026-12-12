# Agent & Contributor Guide — PromptLens

This repository uses a three-crate Rust 2024 workspace pinned via `rust-toolchain.toml`:

- `promptlens-core` — portable core logic (context, prompts, providers, fallback, storage)
- `promptlens-platform` — OS integrations (Windows APIs gated under `#[cfg(windows)]`)
- `promptlens-app` — Windows desktop UI (GPUI)

Always pass `--locked` to Cargo commands so builds honor the committed `Cargo.lock`.

## Local Verification Commands

### Linux / macOS (portable crates)

```bash
cargo fmt --all -- --check
cargo clippy -p promptlens-core -p promptlens-platform --all-targets --locked -- -D warnings
cargo test -p promptlens-core -p promptlens-platform --locked
cargo test -p promptlens-core --examples --locked
```

### Windows (full workspace)

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test -p promptlens-core --examples --locked
cargo build --workspace --locked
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

Before tagging a release (`vX.Y.Z`), ensure the version matches in both `Cargo.toml` (`[workspace.package] version`) and `scripts/install-local.ps1` (`$appVersion`).
