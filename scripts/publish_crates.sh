#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

MODE="dry-run"
ALLOW_DIRTY=0

for arg in "$@"; do
  case "$arg" in
    --list)
      MODE="list"
      ;;
    --dry-run)
      MODE="dry-run"
      ;;
    --execute)
      MODE="execute"
      ;;
    --allow-dirty)
      ALLOW_DIRTY=1
      ;;
    -h|--help)
      cat <<'EOF'
Usage: scripts/publish_crates.sh [--list | --dry-run | --execute] [--allow-dirty]

Computes the exact deterministic Kahn topological publish order of all
publishable workspace crates (`publish != []`) via `cargo metadata`, verifying
that no publishable crate depends on any `publish = false` crate and that the
dependency graph is acyclic.

Modes:
  --list      Print numbered topological publish order and skipped publish=false crates.
  --dry-run   (Default) Run `cargo publish --workspace --dry-run` excluding
              publish=false crates and verify `cargo package --no-verify --list`
              contains no docs/api/ or scripts/ files.
  --execute   Publish each crate in topological order (CI release only; requires
              CARGO_REGISTRY_TOKEN). Skips already-published versions idempotently
              and polls crates.io index up to 180s until visible before dependents.
EOF
      exit 0
      ;;
    *)
      echo "ERROR: unknown argument: $arg" >&2
      exit 2
      ;;
  esac
done

PLAN_OUTPUT="$(
  python3 - "$ROOT_DIR" <<'PY'
import heapq, json, subprocess, sys

root = sys.argv[1]
meta = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        cwd=root,
        text=True,
    )
)

pkgs = {p["name"]: p for p in meta.get("packages", [])}
publishable = {}
unpublished = []

for name, p in pkgs.items():
    pub = p.get("publish")
    if pub is not None and len(pub) == 0:
        unpublished.append(name)
    else:
        publishable[name] = p

unpublished.sort()
unpublished_set = set(unpublished)

# Verify zero publishable crates depend on any publish = false crate
# (normal or build dependencies, and dev-deps only fail if versioned, check all for safety).
invalid_deps = []
adj = {n: set() for n in publishable}
indeg = {n: 0 for n in publishable}

for name, p in publishable.items():
    for dep in p.get("dependencies", []):
        dname = dep["name"]
        dkind = dep.get("kind")  # None = normal, "build", "dev"
        if dname in unpublished_set:
            if dkind != "dev" or dep.get("req") not in (None, "", "*"):
                invalid_deps.append(f"{name} -> {dname} (kind={dkind or 'normal'})")
            continue
        if dname in publishable and dname != name and dkind != "dev":
            if name not in adj[dname]:
                adj[dname].add(name)
                indeg[name] += 1

if invalid_deps:
    sys.stderr.write("ERROR: publishable crate(s) depend on publish = false crate(s):\n")
    for item in sorted(invalid_deps):
        sys.stderr.write(f"  - {item}\n")
    sys.exit(1)

# Kahn's algorithm with deterministic lexicographical tie-breaking.
heap = [n for n, d in indeg.items() if d == 0]
heapq.heapify(heap)
order = []

while heap:
    cur = heapq.heappop(heap)
    order.append(cur)
    for nxt in sorted(adj[cur]):
        indeg[nxt] -= 1
        if indeg[nxt] == 0:
            heapq.heappush(heap, nxt)

if len(order) != len(publishable):
    cycle_nodes = sorted(set(publishable) - set(order))
    sys.stderr.write(f"ERROR: dependency cycle detected among publishable crates: {cycle_nodes}\n")
    sys.exit(1)

for name in order:
    print(f"PUBLISH\t{name}\t{publishable[name]['version']}")
for name in unpublished:
    print(f"SKIP\t{name}\t{pkgs[name]['version']}")
PY
)"

PUBLISH_NAMES=()
PUBLISH_VERSIONS=()
SKIP_NAMES=()

while IFS=$'\t' read -r kind name ver; do
  if [[ "$kind" == "PUBLISH" ]]; then
    PUBLISH_NAMES+=("$name")
    PUBLISH_VERSIONS+=("$ver")
  elif [[ "$kind" == "SKIP" ]]; then
    SKIP_NAMES+=("$name")
  fi
done <<< "$PLAN_OUTPUT"

if [[ "${#PUBLISH_NAMES[@]}" -eq 0 ]]; then
  echo "ERROR: no publishable crates discovered." >&2
  exit 1
fi

print_order() {
  echo "=== Topological crates.io Publish Order (${#PUBLISH_NAMES[@]} crates) ==="
  local i
  for ((i = 0; i < ${#PUBLISH_NAMES[@]}; i++)); do
    printf "%2d. %s@%s\n" "$((i + 1))" "${PUBLISH_NAMES[$i]}" "${PUBLISH_VERSIONS[$i]}"
  done
  echo ""
  echo "=== Skipped publish = false Crates (${#SKIP_NAMES[@]} crates) ==="
  if [[ "${#SKIP_NAMES[@]}" -eq 0 ]]; then
    echo "  (none)"
  else
    local s
    for s in "${SKIP_NAMES[@]}"; do
      echo "  - ${s}"
    done
  fi
}

if [[ "$MODE" == "list" ]]; then
  print_order
  exit 0
fi

if [[ "$MODE" == "dry-run" ]]; then
  print_order
  echo ""
  echo "=== Step 1: Verifying cargo package --no-verify --list cleanliness ==="
  dirty_args=()
  if [[ "$ALLOW_DIRTY" -eq 1 ]]; then
    dirty_args+=(--allow-dirty)
  fi

  for crate in "${PUBLISH_NAMES[@]}"; do
    pkg_files="$(cargo package --no-verify --list "${dirty_args[@]}" -p "$crate")"
    bad_files="$(printf '%s\n' "$pkg_files" | grep -E '(^|/)docs/api/|(^|/)scripts/' || true)"
    if [[ -n "$bad_files" ]]; then
      echo "ERROR: crate '${crate}' packages forbidden files:" >&2
      echo "$bad_files" >&2
      exit 1
    fi
  done
  echo "PACKAGE_LIST_AUDIT=PASS crates=${#PUBLISH_NAMES[@]} forbidden_docs_api_or_scripts=0"

  echo ""
  echo "=== Step 2: Running cargo publish --workspace --dry-run ==="
  publish_cmd=(cargo publish --workspace --dry-run --locked)
  if [[ "$ALLOW_DIRTY" -eq 1 ]]; then
    publish_cmd+=(--allow-dirty)
  fi
  for skip_crate in "${SKIP_NAMES[@]}"; do
    publish_cmd+=(--exclude "$skip_crate")
  done
  echo "RUN: ${publish_cmd[*]}"
  "${publish_cmd[@]}"
  echo "PUBLISH_DRY_RUN=PASS crates=${#PUBLISH_NAMES[@]} excluded=${#SKIP_NAMES[@]}"
  exit 0
fi

if [[ "$MODE" == "execute" ]]; then
  if [[ -z "${CARGO_REGISTRY_TOKEN:-}" ]]; then
    echo "ERROR: CARGO_REGISTRY_TOKEN is unset; refusing to execute publish." >&2
    exit 1
  fi

  print_order
  echo ""
  echo "=== Executing Topological crates.io Publish ==="
  total="${#PUBLISH_NAMES[@]}"
  for ((i = 0; i < total; i++)); do
    crate="${PUBLISH_NAMES[$i]}"
    ver="${PUBLISH_VERSIONS[$i]}"
    spec="${crate}@${ver}"

    if cargo info --registry crates-io -q "$spec" >/dev/null 2>&1; then
      echo "[$((i + 1))/${total}] SKIP ${spec} (already published on crates.io)"
      continue
    fi

    echo "[$((i + 1))/${total}] PUBLISHING ${spec}..."
    cargo publish -p "$crate" --locked

    echo "[$((i + 1))/${total}] Waiting for ${spec} to appear in crates.io index (timeout 180s)..."
    elapsed=0
    step=5
    timeout_secs=180
    visible=0
    while ((elapsed < timeout_secs)); do
      if cargo info --registry crates-io -q "$spec" >/dev/null 2>&1; then
        visible=1
        break
      fi
      sleep "$step"
      elapsed=$((elapsed + step))
    done

    if [[ "$visible" -ne 1 ]]; then
      echo "ERROR: timed out after ${timeout_secs}s waiting for ${spec} on crates.io index" >&2
      exit 1
    fi
    echo "[$((i + 1))/${total}] VERIFIED ${spec} visible on crates.io (${elapsed}s)"
  done

  echo "PUBLISH_EXECUTE=PASS crates=${total}"
  exit 0
fi
