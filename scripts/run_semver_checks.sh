#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PRINT_PLAN=0
for arg in "$@"; do
  case "$arg" in
    --print-plan)
      PRINT_PLAN=1
      ;;
    -h|--help)
      cat <<'EOF'
Usage: scripts/run_semver_checks.sh [--print-plan]

Runs cargo-semver-checks across all publishable library crates discovered from
`cargo metadata --no-deps --format-version 1`.

Baseline resolution per crate:
  1. If published on crates.io (`cargo info --registry crates-io <crate>`):
     compare against the latest crates.io release.
  2. Otherwise (unpublished):
     - Pull request (`GITHUB_EVENT_NAME=pull_request` + `GITHUB_BASE_REF`):
       compare against `origin/${GITHUB_BASE_REF}` with `--release-type minor`.
     - Push / local: compare against the latest `v*` tag if present, else the
       pinned commit in `docs/api/semver-baseline.txt`, with `--release-type minor`.
     - Crates that did not exist at the baseline revision are skipped.

Options:
  --print-plan   Print resolved crates, baseline strategy, and commands without
                 requiring cargo-semver-checks to be installed.
EOF
      exit 0
      ;;
    *)
      echo "ERROR: unknown argument: $arg" >&2
      exit 2
      ;;
  esac
done

if [[ "$PRINT_PLAN" -eq 0 ]]; then
  if ! cargo semver-checks --version >/dev/null 2>&1; then
    echo "ERROR: cargo-semver-checks is not installed." >&2
    echo "Install with: cargo install cargo-semver-checks --locked" >&2
    exit 1
  fi
fi

BASELINE_FILE="$ROOT_DIR/docs/api/semver-baseline.txt"
BASELINE_FILE_REV=""
BASELINE_DECLARED_VER=""

validate_baseline_file_policy() {
  if [[ ! -f "$BASELINE_FILE" ]]; then
    echo "ERROR: missing baseline file: docs/api/semver-baseline.txt" >&2
    exit 1
  fi

  local file_rev=""
  file_rev="$(grep -v '^[[:space:]]*#' "$BASELINE_FILE" | sed '/^[[:space:]]*$/d' | head -n 1 | tr -d '[:space:]')"
  if [[ -z "$file_rev" ]]; then
    echo "ERROR: docs/api/semver-baseline.txt contains no baseline revision" >&2
    exit 1
  fi
  if ! git rev-parse --verify "${file_rev}^{commit}" >/dev/null 2>&1; then
    echo "ERROR: baseline revision '${file_rev}' from docs/api/semver-baseline.txt not found in git history" >&2
    exit 1
  fi

  # Policy Guard: semver-baseline.txt must declare a baseline_version that matches
  # both an explicit CHANGELOG.md `## [X.Y.Z]` release boundary and the baseline
  # commit's Cargo.toml workspace version (prevents silent mid-version resets).
  local declared_ver=""
  declared_ver="$(sed -n 's/^[[:space:]]*#[[:space:]]*baseline_version:[[:space:]]*//p' "$BASELINE_FILE" | head -n 1 | tr -d '[:space:]')"
  if [[ -z "$declared_ver" ]]; then
    echo "ERROR: docs/api/semver-baseline.txt must declare '# baseline_version: X.Y.Z'" >&2
    exit 1
  fi
  if [[ ! -f "$ROOT_DIR/CHANGELOG.md" ]] || ! grep -Fq "## [${declared_ver}]" "$ROOT_DIR/CHANGELOG.md"; then
    echo "ERROR: semver baseline version '${declared_ver}' has no documented '## [${declared_ver}]' boundary in CHANGELOG.md" >&2
    exit 1
  fi
  local rev_cargo_ver=""
  rev_cargo_ver="$(git show "${file_rev}:Cargo.toml" 2>/dev/null | sed -n '/^\[workspace\.package\]/,/^\[/ s/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
  if [[ "$rev_cargo_ver" != "$declared_ver" ]]; then
    echo "ERROR: semver-baseline.txt commit '${file_rev}' has Cargo.toml version '${rev_cargo_ver}' != declared baseline_version '${declared_ver}'" >&2
    exit 1
  fi

  BASELINE_FILE_REV="$(git rev-parse "${file_rev}^{commit}")"
  BASELINE_DECLARED_VER="$declared_ver"
}

resolve_git_baseline() {
  validate_baseline_file_policy

  local event_name="${GITHUB_EVENT_NAME:-}"
  local base_ref="${GITHUB_BASE_REF:-}"

  if [[ "$event_name" == "pull_request" && -n "$base_ref" ]]; then
    local pr_ref="origin/${base_ref}"
    if git rev-parse --verify "${pr_ref}^{commit}" >/dev/null 2>&1; then
      BASELINE_STRATEGY="pr-base (${pr_ref})"
      BASELINE_REV="$(git rev-parse "${pr_ref}^{commit}")"
      return 0
    fi
    echo "ERROR: pull request base ref '${pr_ref}' not found in git history (ensure fetch-depth: 0)." >&2
    exit 1
  fi

  local latest_tag=""
  latest_tag="$(git describe --tags --abbrev=0 --match 'v*' 2>/dev/null || true)"
  if [[ -n "$latest_tag" ]]; then
    BASELINE_STRATEGY="latest-tag (${latest_tag})"
    BASELINE_REV="$(git rev-parse "${latest_tag}^{commit}")"
    return 0
  fi

  BASELINE_STRATEGY="baseline-file (docs/api/semver-baseline.txt @ v${BASELINE_DECLARED_VER})"
  BASELINE_REV="$BASELINE_FILE_REV"
}

BASELINE_STRATEGY=""
BASELINE_REV=""
resolve_git_baseline

CRATE_LINES=()
while IFS= read -r line; do
  [[ -n "$line" ]] && CRATE_LINES+=("$line")
done < <(
  python3 - "$ROOT_DIR" <<'PY'
import json, pathlib, subprocess, sys

root = pathlib.Path(sys.argv[1]).resolve()
meta = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        cwd=str(root),
        text=True,
    )
)
rows = []
for pkg in meta.get("packages", []):
    pub = pkg.get("publish")
    if pub is not None and len(pub) == 0:
        continue
    has_lib = any(
        bool({"lib", "rlib", "proc-macro"} & set(t.get("kind", [])))
        for t in pkg.get("targets", [])
    )
    if not has_lib:
        continue
    manifest_rel = pathlib.Path(pkg["manifest_path"]).resolve().relative_to(root).as_posix()
    rows.append((pkg["name"], manifest_rel))

rows.sort(key=lambda r: (0 if r[0] == "docx4" else 1, r[0]))
for name, rel in rows:
    print(f"{name}\t{rel}")
PY
)

if [[ "${#CRATE_LINES[@]}" -eq 0 ]]; then
  echo "ERROR: no publishable library crates found in workspace." >&2
  exit 1
fi

echo "=== docx4 cargo-semver-checks plan ==="
echo "publishable_lib_crates=${#CRATE_LINES[@]}"
echo "unpublished_fallback_strategy=${BASELINE_STRATEGY}"
echo "unpublished_fallback_rev=${BASELINE_REV}"

checked=0
skipped=0

for entry in "${CRATE_LINES[@]}"; do
  IFS=$'\t' read -r crate manifest_rel <<< "$entry"

  if cargo info --registry crates-io -q "$crate" >/dev/null 2>&1; then
    source_mode="crates.io"
    cmd=(cargo semver-checks --package "$crate")
  else
    if ! git cat-file -e "${BASELINE_REV}:${manifest_rel}" 2>/dev/null; then
      echo "SKIP ${crate}: manifest ${manifest_rel} absent at baseline ${BASELINE_REV}"
      skipped=$((skipped + 1))
      continue
    fi
    source_mode="git:${BASELINE_REV}"
    cmd=(cargo semver-checks --package "$crate" --baseline-rev "$BASELINE_REV" --release-type minor)
  fi

  if [[ "$PRINT_PLAN" -eq 1 ]]; then
    echo "PLAN [${source_mode}] ${crate}: ${cmd[*]}"
  else
    echo "CHECK [${source_mode}] ${crate}: ${cmd[*]}"
    "${cmd[@]}"
  fi
  checked=$((checked + 1))
done

if [[ "$PRINT_PLAN" -eq 1 ]]; then
  echo "SEMVER_PLAN=OK planned=${checked} skipped=${skipped}"
else
  echo "SEMVER_CHECKS=PASS checked=${checked} skipped=${skipped}"
fi
