# Policy Decisions

This document records durable architectural, security, and release policy decisions for `docx4`.

## 1. Zero External Cargo Dependencies

- **Decision**: `Cargo.lock` contains workspace crates only (`0` third-party crates).
- **Rationale**: Eliminates transitive supply-chain risk, guarantees deterministic `wasm32-unknown-unknown` builds, and avoids C/C++ `-sys` build toolchains.
- **Enforcement**: `scripts/audit_genuine_loc.py --strict`, `deny.toml`, and CI lockfile check.

## 2. Memory Safety (`0` `unsafe` Blocks)

- **Decision**: All 32 native crates declare `#![forbid(unsafe_code)]`; `docx4-wasm` declares `#![cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]` and maintains `0` `unsafe` blocks on every target.
- **Cross-Platform CSPRNG**: Unix targets read `/dev/urandom`; Windows and other non-Unix native targets use a pure-Rust SHA-256 CTR-DRBG seeded from `std::collections::hash_map::RandomState` (backed by OS `BCryptGenRandom` inside `std`) plus monotonic time/thread/process mixing with forward-secret rekeying; `wasm32` requires explicit host Web Crypto seeding (`docx4_seed_rng`) and fails closed otherwise.

## 3. Fail-Closed Untrusted Input Handling

- **Decision**: Every container, XML, image, font, metafile, and legacy binary parser enforces explicit byte, entry, pixel, compression-ratio, and recursion depth caps, rejecting DTD/XXE, path traversal, active macros, SSRF beacons, and malformed structures fail-closed.

## 4. Deterministic Rendering & Bundled Reference Fonts

- **Decision**: Bundle OFL metric-compatible `assets/fonts/Carlito-*.ttf` and honor `DOCX4_FONT_DIR` (native) / `host-fonts-v1` (WASM) so native CLI, CI runners (Linux/macOS/Windows), and WebAssembly produce bit-exact (`0-LSB`) PNG/RGBA8 renders and byte-reproducible PDF 1.7 outputs.

## 5. WASM Provenance & CI Verification Order

- **Decision**: `web/PROVENANCE.json` pins SHA-256 digests and export counts of the committed `web/docx4_wasm.wasm` and generated `web/dist/*`. CI runs `npm run build && npm run verify:provenance` **before** rebuilding a fresh Linux WASM binary so cross-OS compiler codegen differences never falsely invalidate the committed artifact while still verifying fresh compilation, `0-LSB` parity, and standalone ESM imports across all 11 local `web/` exports.

## 6. Supply-Chain Pinning, Publish Scope & API Compatibility Guards

- **Decision**: Every GitHub Actions `uses:` reference is pinned to a full 40-character commit SHA. All workflow expressions passed into shell steps are bound via `env:` to eliminate shell injection. Releases attach 4-target native binaries, deterministic `docx4_wasm.wasm` + `PROVENANCE.json`, CycloneDX SBOM, and `SHA256SUMS.txt` to GitHub Releases; the 31 library crates (`docx4` facade and its transitive dependencies) publish to `crates.io` in Kahn topological order via `scripts/publish_crates.sh`, while `docx4-cli` and `docx4-wasm` remain `publish = false` and `web/` remains a private local WebAssembly studio (`"private": true`, no npm registry publishing).
- **Public API & SemVer Guards**: `scripts/public_api_snapshot.py --check` enforces `docs/api/public-api.snapshot.txt` in CI, and `scripts/run_semver_checks.sh` runs `cargo-semver-checks` across all publishable library crates (against `crates.io` once published, or against `origin/${GITHUB_BASE_REF}` / latest `v*` tag / `docs/api/semver-baseline.txt` beforehand).

## 7. Independent Implementation & Reference Study Policy

- **Decision**: Study of public specifications as well as external reference source code, logic, algorithms, and format edge cases is permitted to design independent from-scratch implementations, while copying, direct translation, or mechanical porting of any external source code remains strictly prohibited.
- **Rationale**: Allows tracking real-world parser edge cases and algorithmic improvements across reference implementations while preserving original pure-Rust ownership and zero-dependency licensing integrity.
