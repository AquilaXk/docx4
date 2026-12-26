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

- **Decision**: Bundle permissively licensed metric-compatible fonts in `assets/fonts/` (`Carlito-*.ttf` OFL-1.1 v1.103, `Caladea-*.ttf` Apache-2.0 v1.002, `LiberationSerif-*.ttf` OFL-1.1 v2.1.5) and honor `DOCX4_FONT_DIR` (native) / `host-fonts-v1` (WASM) so native CLI, CI runners (Linux/macOS/Windows), and WebAssembly produce bit-exact (`0-LSB`) PNG/RGBA8 renders and byte-reproducible PDF 1.7 outputs. Linux visual parity CI registers `assets/fonts/*.ttf` together with `/etc/fonts/conf.d/09-docx4-metric-aliases.conf` ahead of distro font packages so both `docx4` and the headless reference renderer use identical metric tables.
- **Visual Parity Ratchet & Pragmatic Cross-Engine Boundary**: `scripts/visual_parity_writer.py` evaluates `>= 50` stratified real corpus documents against `docs/visual-baseline.json`, enforcing exact page-count parity, exact canvas dimension budgets (`--max-dim-mismatches 5` for the 5 legacy `11900x16840` near-A4 fixtures that the headless reference snaps to ISO A4 `1241x1754` while `docx4` honors exact `<w:pgSz>`), per-document regression epsilons (`-0.015` SSIM, `-0.5pp` Whole `<=16`, `-1.5pp` FG `<=16`, `-0.02` Ink IoU), and per-document floors alongside `scripts/corpus_roundtrip_reopen.py` canonical XML diff and external headless reopen verification.
- **0-LSB Scope & Rasterizer Trade-Off**: True `0-LSB` (`exact_diff_px == 0`) is enforced internally (native CLI vs WASM `host-fonts-v1`, multi-thread tile pools, and repeated PDF 1.7 exports) rather than across external engines. `docx4-render` uses a deterministic pure-Rust analytical 4x-supersampled software rasterizer without TrueType bytecode hinting or subpixel LCD filtering, whereas the external PDF reference path uses FreeType/Poppler hinting and rasterization; accordingly, external parity is tracked primarily by non-white foreground metrics (`FG Exact`, `FG <=16`, `FG +/-1px`, `Ink IoU`, `FG SSIM`) alongside whole-page metrics, and explicit blank-page / dimension-mismatch counts are emitted in every report.
- **Reference Oracle & Font Registry Limits**: The headless reference renderer itself diverges from reference desktop word processors on margin comment balloons (omitted in default PDF export) and on proprietary font families absent from the host OS. `docx4` ships 3 bundled metric-compatible families in `assets/fonts/` plus optional host/embedded font registration (`DOCX4_FONT_DIR`, `host-fonts-v1`, `.odttf`), so bit-exact WASM/native parity requires registering identical font bytes via `host-fonts-v1`.

## 5. WASM Provenance & CI Verification Order

- **Decision**: `web/PROVENANCE.json` pins SHA-256 digests and export counts of the committed `web/docx4_wasm.wasm` and generated `web/dist/*`. CI runs `npm run build && npm run verify:provenance` **before** rebuilding a fresh Linux WASM binary so cross-OS compiler codegen differences never falsely invalidate the committed artifact while still verifying fresh compilation, `0-LSB` parity, and standalone ESM imports across all 11 local `web/` exports.

## 6. Supply-Chain Pinning, Publish Scope & API Compatibility Guards

- **Decision**: Every GitHub Actions `uses:` reference is pinned to a full 40-character commit SHA. All workflow expressions passed into shell steps are bound via `env:` to eliminate shell injection. Releases attach 4-target native binaries, deterministic `docx4_wasm.wasm` + `PROVENANCE.json`, CycloneDX SBOM, and `SHA256SUMS.txt` to GitHub Releases; the 31 library crates (`docx4` facade and its transitive dependencies) publish to `crates.io` in Kahn topological order via `scripts/publish_crates.sh`, while `docx4-cli` and `docx4-wasm` remain `publish = false` and `web/` remains a private local WebAssembly studio (`"private": true`, no npm registry publishing).
- **Public API & SemVer Guards**: `scripts/public_api_snapshot.py --check` enforces `docs/api/public-api.snapshot.txt` in CI, and `scripts/run_semver_checks.sh` runs `cargo-semver-checks` across all publishable library crates (against `crates.io` once published, or against `origin/${GITHUB_BASE_REF}` / latest `v*` tag / `docs/api/semver-baseline.txt` beforehand). `scripts/run_semver_checks.sh` also enforces that `docs/api/semver-baseline.txt` declares a `baseline_version` matching both a documented `## [X.Y.Z]` section in `CHANGELOG.md` and the baseline commit's `Cargo.toml` workspace version, preventing silent baseline resets within an existing version.
- **Benchmark & Fuzz Gates**: `scripts/check_bench_regression.py` runs warm-up + median-of-5 sampling with a `<= 2.0x` regression ceiling against `docs/bench-baseline.json`, and `fuzz/corpus/<target>/` seeds all 4 `libFuzzer` targets for push replay and scheduled extended runs.

## 7. Independent Implementation & Reference Study Policy

- **Decision**: Study of public specifications as well as external reference source code, logic, algorithms, and format edge cases is permitted to design independent from-scratch implementations, while copying, direct translation, or mechanical porting of any external source code remains strictly prohibited.
- **Rationale**: Allows tracking real-world parser edge cases and algorithmic improvements across reference implementations while preserving original pure-Rust ownership and zero-dependency licensing integrity.
