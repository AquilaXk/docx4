# Contributing to docx4

Thank you for your interest in contributing to `docx4`.

## Core Engineering Invariants

All changes must preserve the repository's specification-driven and reliability guarantees:

- **Zero external Cargo dependencies**: `Cargo.lock` must contain workspace path crates only.
- **Memory safety**: `#![forbid(unsafe_code)]` on all 32 native workspace crates and `cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))` on `docx4-wasm`, with zero `unsafe` blocks on any target.
- **No production panics or stubs**: zero `.unwrap()`, `.expect()`, `todo!()`, or `unimplemented!()` in production `src/` code, and zero `pub fn -> Result<_, String>`.
- **Specification provenance**: derive behavior exclusively from public specifications (`ECMA-376`, `[MS-DOC]`, `[MS-CFB]`, `[MS-OFFCRYPTO]`, OpenType, Unicode UAX, ISO 32000-1). Never copy or inspect copyleft office-suite codebases (see [`PROVENANCE.md`](PROVENANCE.md)).
- **Fail-Closed untrusted input handling**: enforce explicit byte, entry, pixel, and recursion depth caps on all parsers and decoders, accompanied by adversarial input tests.

## Local Development & Verification

Minimum supported Rust version (MSRV): **Rust 1.88** (`Cargo.toml`). Node.js **>= 24** is required for the local WebAssembly studio under `web/`.

```bash
# Formatting, strict Clippy, and rustdoc
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked

# Full 33-crate workspace test suite
DOCX4_FONT_DIR=assets/fonts cargo test --workspace --locked

# Structural hygiene, wiring, corpus SHA-256, and README audit
python3 scripts/audit_genuine_loc.py --strict

# Public API snapshot, SemVer guard, and topological crates.io publish dry-run
python3 scripts/public_api_snapshot.py --check
./scripts/run_semver_checks.sh --print-plan
./scripts/publish_crates.sh --list
./scripts/publish_crates.sh --dry-run

# Deterministic WASM build, provenance, and browser package checks
RUSTFLAGS="--remap-path-prefix=$PWD=/workspace" \
  cargo build --release --locked -p docx4-wasm --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/docx4_wasm.wasm web/docx4_wasm.wasm
npm --prefix web run build
node web/verify-provenance.mjs --generate
npm --prefix web run verify:provenance
npm --prefix web test
node web/dev-server.mjs --check
```

## Submitting Changes

1. Fork the repository and create a focused branch (`feat/...`, `fix/...`, `docs/...`, `refactor/...`, `perf/...`).
2. Keep commits concise and scoped to a single logical change.
3. Run all verification commands above before opening a pull request.
4. Fill out the checklist in [`.github/PULL_REQUEST_TEMPLATE.md`](.github/PULL_REQUEST_TEMPLATE.md).

## Licensing

By contributing to `docx4`, you agree that your contributions will be dual-licensed under `MIT OR Apache-2.0` (see [`LICENSE`](LICENSE)).
