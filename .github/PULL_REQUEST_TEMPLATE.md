## Summary

- What changed and why:

## Related Issue

Fixes #<!-- issue number if applicable -->

## Verification

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [ ] `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`
- [ ] `DOCX4_FONT_DIR=assets/fonts cargo test --workspace --locked`
- [ ] `python3 scripts/public_api_snapshot.py --check`
- [ ] `python3 scripts/audit_genuine_loc.py --strict`
- [ ] If `crates/docx4-wasm` or `web/` changed: rebuilt deterministic `.wasm`, updated `web/PROVENANCE.json`, and passed `npm --prefix web test` + `npm --prefix web run verify:provenance` + `node web/dev-server.mjs --check`

## Engineering & Security Checklist

- [ ] Zero external Cargo dependencies added (`Cargo.lock` remains workspace-only)
- [ ] Zero `unsafe` blocks, zero production `.unwrap()`/`.expect()`/`todo!()`, zero `pub fn -> Result<_, String>`
- [ ] Untrusted input paths enforce explicit size, count, and depth bounds (Fail-Closed)
- [ ] No hardcoded secrets, local paths, or external brand names outside `THIRD_PARTY_NOTICES.md`
