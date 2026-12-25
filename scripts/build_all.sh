#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

echo "[1/6] Running structural hygiene audit, formatting, clippy, and rustdoc..."
python3 scripts/audit_genuine_loc.py --strict
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked

echo "[2/6] Running full workspace test suite (all targets + doctests)..."
DOCX4_FONT_DIR="$ROOT/assets/fonts" cargo test --workspace --all-targets --locked
DOCX4_FONT_DIR="$ROOT/assets/fonts" cargo test --workspace --doc --locked

echo "[3/6] Building native release CLI (docx4)..."
cargo build --release -p docx4-cli --bin docx4 --locked

echo "[4/6] Running self-contained visual & determinism smoke gate..."
GATE_DIR="$(mktemp -d)"
trap 'rm -rf "$GATE_DIR"' EXIT
DOCX4_FONT_DIR="$ROOT/assets/fonts" ./target/release/docx4 init-sample -o "$GATE_DIR/sample.docx"
DOCX4_FONT_DIR="$ROOT/assets/fonts" ./target/release/docx4 validate "$GATE_DIR/sample.docx" --strict
DOCX4_FONT_DIR="$ROOT/assets/fonts" ./target/release/docx4 convert "$GATE_DIR/sample.docx" "$GATE_DIR/sample_rt.docx"
DOCX4_FONT_DIR="$ROOT/assets/fonts" ./target/release/docx4 render "$GATE_DIR/sample.docx" "$GATE_DIR/png_a" --dpi 120
DOCX4_FONT_DIR="$ROOT/assets/fonts" ./target/release/docx4 render "$GATE_DIR/sample_rt.docx" "$GATE_DIR/png_b" --dpi 120
./target/release/docx4 render-diff "$GATE_DIR/png_a/page_001.png" "$GATE_DIR/png_b/page_001.png" --threshold 2.0 --diff-out "$GATE_DIR/diff.png"
DOCX4_FONT_DIR="$ROOT/assets/fonts" ./target/release/docx4 export-svg "$GATE_DIR/sample.docx" "$GATE_DIR/svgs"
DOCX4_FONT_DIR="$ROOT/assets/fonts" ./target/release/docx4 pdf "$GATE_DIR/sample.docx" "$GATE_DIR/out1.pdf"
DOCX4_FONT_DIR="$ROOT/assets/fonts" ./target/release/docx4 pdf "$GATE_DIR/sample.docx" "$GATE_DIR/out2.pdf"
cmp -s "$GATE_DIR/out1.pdf" "$GATE_DIR/out2.pdf"

echo "[5/6] Building deterministic wasm32-unknown-unknown cdylib & @aquilaxk/docx4-wasm..."
RUSTFLAGS="--remap-path-prefix=${ROOT}=/workspace" \
  cargo build --release --locked -p docx4-wasm --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/docx4_wasm.wasm web/docx4_wasm.wasm
npm run build
node web/verify-provenance.mjs --generate
npm run verify:provenance

echo "[6/6] Running Node.js WASM E2E (0-LSB parity), pack:check, and ESM export smoke..."
DOCX4_FONT_DIR="$ROOT/assets/fonts" npm test
npm run pack:check
node web/dev-server.mjs --check

echo "ALL_BUILDS_AND_TESTS_PASSED"
