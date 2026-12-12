# AGENTS.md

Instructions for developers and coding agents working in `playertwo1/prompt-lens`.

## Workspace Overview

This repository is a Cargo workspace (Rust 2024 edition) with three crates:

- `crates/promptlens-core`: Context collection, prompt construction, providers, fallback logic, and local storage. Windows-specific dependencies are gated behind `cfg(windows)`.
- `crates/promptlens-platform`: System tray, global hotkeys, clipboard/paste integration, and Windows Credential Manager support. Windows-specific dependencies are gated behind `cfg(windows)`.
- `crates/promptlens-app`: GPUI desktop application binary (`promptlens`). Depends unconditionally on `windows` and uses `winresource` in `build.rs` on Windows, so full workspace builds and tests require Windows.

## Local Verification Commands (CI Parity)

Always pass `--locked` to Cargo so local runs use the exact dependency graph recorded in `Cargo.lock`, matching `.github/workflows/ci.yml`.

### Linux (`linux-core-check`)

Scope commands to the portable crates (`promptlens-core` and `promptlens-platform`):

```bash
cargo test --locked -p promptlens-core -p promptlens-platform
cargo run --locked -p promptlens-core --example avaliar
```

### Windows — Workspace Tests (`windows-test`)

Run the full workspace unit test suite (all three crates) and the offline evaluation check:

```powershell
cargo test --workspace --locked
cargo run --locked -p promptlens-core --example avaliar
```

### Windows — Release Build (`windows-release-build`)

Compile the optimized release binary (using the workspace `[profile.release]` settings and Windows resource embedding in `crates/promptlens-app/build.rs`):

```powershell
cargo build --release --locked
```

## Notes

- The `avaliar` example (`crates/promptlens-core/examples/avaliar.rs`) runs completely offline with synthetic test cases and requires no network access or API keys.
- CI runs `linux-core-check`, `windows-test`, and `windows-release-build` in parallel on pushes to `main` and pull requests targeting `main`, cancelling superseded in-progress runs for the same ref.
