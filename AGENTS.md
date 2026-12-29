# AGENTS.md

Instructions for developers and coding agents working in `playertwo1/prompt-lens`.

## Workspace Overview

This repository is a Cargo workspace (Rust 2024 edition, toolchain pinned in `rust-toolchain.toml`) with three crates:

- `crates/promptlens-core`: Context collection, prompt construction, providers, fallback logic, and local storage. Windows-specific dependencies are gated behind `cfg(windows)`.
- `crates/promptlens-platform`: System tray, global hotkeys, clipboard/paste integration, and Windows Credential Manager support. Windows-specific dependencies are gated behind `cfg(windows)`.
- `crates/promptlens-app`: GPUI desktop application binary (`promptlens`). Uses the Windows integrations unconditionally and embeds Windows resources via `winresource` in `build.rs` (which fails if `assets/promptlens.ico` is missing), so full workspace builds and tests require a Windows MSVC host.

## Local Hook Setup

Install the local `pre-commit` hooks once after cloning:

```bash
pre-commit install
```

Run all configured hooks manually across the repository:

```bash
pre-commit run --all-files
```

- `cargo-fmt` runs `cargo fmt --all -- --check` when commits touch `.rs` files, `Cargo.toml` (root or crate manifests), `rustfmt.toml`, or `rust-toolchain.toml`.
- `cargo-clippy` runs via `scripts/precommit_clippy.py` (`language: python`), so it works in native Windows PowerShell without requiring `sh` or `uname`. On Windows (`win32`, `msys`, `cygwin`) it checks `--workspace`; on Linux, macOS, and WSL Linux shells it checks `-p promptlens-core -p promptlens-platform`. It triggers when commits touch `.rs` files, `Cargo.toml` (root or crate manifests), `Cargo.lock`, or `rust-toolchain.toml`.
- `no-crate-wide-allow` blocks crate-wide `#![allow(...)]` and `#![cfg_attr(..., allow(...))]` attributes in `.rs` files.
- `android-lint` runs via `scripts/precommit_android_lint.py` (`language: python`), invoking `gradlew.bat` on Windows (`win32`, `msys`, `cygwin`) and `./gradlew` on Unix to execute `spotlessCheck detekt --console=plain` in `android/` without requiring `sh`. It triggers when commits touch `android/` Kotlin (`.kt`), Gradle (`.kts`, `libs.versions.toml`, `gradle.properties`), `.editorconfig`, or Detekt config/baseline files.

All four hooks run in strict mode (`cargo-fmt`, `cargo-clippy`, `no-crate-wide-allow`, and `android-lint`) and fail with a non-zero exit code on any formatting, lint, static analysis, or crate-wide `#![allow(...)]` violation. Do not bypass hooks with `--no-verify`.

## Local Verification Commands (CI Parity)

Always pass `--locked` to Cargo so local runs use the exact dependency graph recorded in `Cargo.lock`, matching `.github/workflows/ci.yml` and `.github/workflows/lint.yml`.

### Formatting (all platforms)

Formatting is pinned in `rustfmt.toml` (`edition = "2024"`, `style_edition = "2024"`, `max_width = 100`, `newline_style = "Unix"`):

```bash
cargo fmt --all -- --check
```

To skip the one-time baseline formatting commit in `git blame`, configure:

```bash
git config blame.ignoreRevsFile .git-blame-ignore-revs
```

### Linux / macOS — Portable Crate Checks (`linux-core-check`)

Because `promptlens-app` only builds on Windows, scope commands on non-Windows hosts to the portable crates (`promptlens-core` and `promptlens-platform`):

```bash
cargo clippy -p promptlens-core -p promptlens-platform --all-targets --locked -- -D warnings
cargo test --locked -p promptlens-core -p promptlens-platform
cargo test --locked -p promptlens-core --examples
cargo run --locked -p promptlens-core --example avaliar
python3 -B -m unittest discover -s scripts -p "test_*.py" -v
python3 -B scripts/check_workflows.py
```

### Windows — Workspace Checks (`windows-test`)

Run the full Clippy lint suite, workspace unit tests (all three crates), and the offline evaluation check:

```powershell
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --locked -p promptlens-core --examples
cargo run --locked -p promptlens-core --example avaliar
python -B -m unittest discover -s scripts -p "test_*.py" -v
```

### Windows — Release Build (`windows-release-build`)

Compile the optimized release binary (using the workspace `[profile.release]` settings and Windows resource embedding in `crates/promptlens-app/build.rs`):

```powershell
cargo build --release --locked
```

To also produce the release ZIP, standalone EXE and `SHA256SUMS.txt` locally (under `dist/release`):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\package-windows.ps1
```

Tagging `windows-vX.Y.Z` runs `.github/workflows/release.yml`, which verifies `[workspace.package] version` parity in `Cargo.toml`, normalizes the tag to `vX.Y.Z` for `scripts/package-windows.ps1` artifact filenames, builds and packages the Windows release binary, and gates publication on the reusable `ci.yml` (skipping the duplicate `windows-release-build`), `lint.yml`, and `hygiene.yml` workflows. The `publish` job is gated by the protected GitHub Environment `release-windows` (configured with tag deployment rules / required reviewers). Publishing is idempotent: if a GitHub Release already exists for the tag (for example, a draft release or a re-run), it updates assets via `gh release upload --clobber`; otherwise it creates a new release with `gh release create --generate-notes`. Run the local verification commands in [Local Verification Commands (CI Parity)](#local-verification-commands-ci-parity) before tagging a release.

### Android — Gradle Checks (`android-check` & `android-lint`)

Check Kotlin formatting (Spotless + ktlint) and static analysis (Detekt) across `:app`, `:core`, and `:codex` with JDK 21 from `android/`:

```bash
cd android
./gradlew spotlessCheck detekt --console=plain
```

Auto-format Kotlin sources and Gradle scripts with Spotless:

```bash
cd android
./gradlew spotlessApply
```

Run the Android unit tests across all three Gradle modules (`:core`, `:codex`, `:app`), Android lint, debug APK, and minified release APK build with JDK 21 from `android/`:

```bash
cd android
./gradlew :core:test :codex:test :app:testDebugUnitTest :app:lintDebug :app:assembleDebug :app:assembleRelease --console=plain
```

On Windows PowerShell, invoke the batch wrapper instead:

```powershell
cd android
.\gradlew.bat spotlessCheck detekt --console=plain
.\gradlew.bat :core:test :codex:test :app:testDebugUnitTest :app:lintDebug :app:assembleDebug :app:assembleRelease --console=plain
```

Tagging `android-vX.Y.Z` runs `.github/workflows/android-release.yml`, which verifies `versionName` parity in `android/app/build.gradle.kts`, runs `spotlessCheck`, `detekt`, Android unit tests, `:app:lintDebug`, `:app:lintRelease`, builds an unsigned release APK in the unprivileged `build` job, and runs the reusable `hygiene.yml` workflow. Signing and publication run in the `publish` job gated by the protected GitHub Environment `release-android`, where the signing secrets (`ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`) are scoped; `publish` decodes the keystore, signs and verifies the APK with `apksigner`, generates and verifies `SHA256SUMS.txt`, removes the temporary keystore (`if: always()`), attests build provenance, and publishes the GitHub Release idempotently. Local `:app:assembleRelease` builds produce an unsigned APK when `ANDROID_KEYSTORE_PATH`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, and `ANDROID_KEY_PASSWORD` are not provided.

## Lint Hygiene Rules

- Workspace lints are configured centrally in `[workspace.lints]` in `Cargo.toml` and inherited via `[lints] workspace = true` in every crate manifest.
- Do not add crate-wide `#![allow(...)]` or `#![cfg_attr(..., allow(...))]` suppressions. If an intentional stub requires suppression, use a narrow item-level `#[expect(..., reason = "...")]` attribute. To run the same check locally across all tracked Rust files:

  ```bash
  git grep -En '^[[:space:]]*#[[:space:]]*![[:space:]]*\[[[:space:]]*(allow|cfg_attr[[:space:]]*\(.*,[[:space:]]*allow)[[:space:]]*\(' -- '*.rs'
  ```

  (Expected output: no matches, exit code `1`.)
- Keep `Cargo.lock` unchanged unless dependencies are intentionally added or updated.

## Notes

- The `avaliar` example (`crates/promptlens-core/examples/avaliar.rs`) runs completely offline with synthetic test cases and requires no network access or API keys.
- CI runs `linux-core-check`, `windows-test`, `windows-release-build`, and `android-check` in parallel on pushes to `main` and pull requests targeting `main`, cancelling superseded in-progress pull request runs for the same ref. `lint.yml` (Rust fmt + Clippy and Android Spotless + Detekt) and `hygiene.yml` (no tracked binaries, files over 500 KB, or crate-wide `#![allow(...)]` suppressions) run alongside it. All three workflows also expose `workflow_call` so `release.yml` runs the same CI, lint, and hygiene gates on `windows-vX.Y.Z` tags before attesting and publishing a GitHub Release.
