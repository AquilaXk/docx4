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

Non-Bypass SemVer Baseline Policy:
  1. Published crates (`cargo info --registry crates-io <crate>`):
     compare against the latest crates.io release.
  2. Unpublished crates:
     - ALWAYS runs cargo-semver-checks against the previous baseline commit or
       latest `v*` tag (NEVER skipped even if Cargo.toml, CHANGELOG.md, and
       docs/api/semver-baseline.txt are edited in the same commit/PR!).
     - Forbids self-comparison (`semver-baseline.txt` == HEAD).
     - Forbids in-place baseline advances within the same `X.Y.Z` version.
     - Requires an explicit, non-empty `### Breaking Changes` section under
       `## [X.Y.Z]` in `CHANGELOG.md` whenever a baseline intentionally advances
       or the workspace version crosses a SemVer breaking boundary.
     - Enforces `--release-type minor` (zero breaking changes) within the same
       breaking version line, and runs `--release-type major` against the prior
       baseline when crossing a documented breaking version boundary.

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
BASELINE_STRATEGY=""
BASELINE_REV=""
EFFECTIVE_RELEASE_TYPE="minor"

PLAN_ENV="$(
  python3 - "$ROOT_DIR" "${GITHUB_EVENT_NAME:-}" "${GITHUB_BASE_REF:-}" <<'PY'
import pathlib, re, shlex, subprocess, sys

root = pathlib.Path(sys.argv[1]).resolve()
event_name = sys.argv[2]
base_ref = sys.argv[3]

def git_out(*args: str, check: bool = True) -> str:
    p = subprocess.run(["git", *args], cwd=str(root), capture_output=True, text=True)
    if check and p.returncode != 0:
        raise RuntimeError(p.stderr.strip() or f"git {' '.join(args)} failed")
    return p.stdout.strip()

def git_ok(*args: str) -> bool:
    return subprocess.run(["git", *args], cwd=str(root), capture_output=True, text=True).returncode == 0

def parse_semver(ver: str):
    m = re.match(r"^(\d+)\.(\d+)\.(\d+)(?:[-+].*)?$", ver.strip())
    if not m:
        raise RuntimeError(f"invalid SemVer version: {ver!r}")
    return (int(m.group(1)), int(m.group(2)), int(m.group(3)))

def is_breaking_bump(old_v: str, new_v: str) -> bool:
    o_maj, o_min, o_pat = parse_semver(old_v)
    n_maj, n_min, n_pat = parse_semver(new_v)
    if (n_maj, n_min, n_pat) <= (o_maj, o_min, o_pat):
        return False
    if o_maj == 0:
        return n_maj > 0 or n_min > o_min
    return n_maj > o_maj

def extract_workspace_version(cargo_toml_text: str) -> str:
    in_ws = False
    for line in cargo_toml_text.splitlines():
        s = line.strip()
        if s.startswith("["):
            in_ws = (s == "[workspace.package]")
            continue
        if in_ws:
            m = re.match(r'^version\s*=\s*"([^"]+)"', s)
            if m:
                return m.group(1)
    raise RuntimeError("failed to extract [workspace.package] version from Cargo.toml")

def parse_baseline_text(txt: str, label: str, allow_inferred_ver: bool = False):
    rev = ""
    ver = ""
    for line in txt.splitlines():
        s = line.strip()
        if not s:
            continue
        m = re.match(r"^#\s*baseline_version:\s*(\S+)", s)
        if m and not ver:
            ver = m.group(1)
            continue
        if not s.startswith("#") and not rev:
            rev = s
    if not rev:
        raise RuntimeError(f"{label} contains no baseline revision")
    if not ver:
        if allow_inferred_ver and git_ok("rev-parse", "--verify", f"{rev}^{{commit}}"):
            ver = extract_workspace_version(git_out("show", f"{rev}:Cargo.toml"))
        else:
            raise RuntimeError(f"{label} must declare '# baseline_version: X.Y.Z'")
    return rev, ver

def check_changelog_section(changelog_text: str, version: str, require_breaking: bool):
    header_pat = re.compile(rf"^##\s+\[{re.escape(version)}\](?:\s|$)", re.M)
    m = header_pat.search(changelog_text)
    if not m:
        raise RuntimeError(f"CHANGELOG.md missing release section '## [{version}]'")
    rest = changelog_text[m.end():]
    next_h = re.search(r"^##\s+\[", rest, re.M)
    section = rest[:next_h.start()] if next_h else rest
    if require_breaking:
        bm = re.search(r"^###\s+Breaking Changes\s*$", section, re.M)
        if not bm:
            raise RuntimeError(
                f"CHANGELOG.md section '## [{version}]' must contain an explicit '### Breaking Changes' subsection"
            )
        after_b = section[bm.end():]
        next_sub = re.search(r"^###\s+", after_b, re.M)
        b_body = after_b[:next_sub.start()] if next_sub else after_b
        if not any(ln.strip().startswith("-") and len(ln.strip()) > 2 for ln in b_body.splitlines()):
            raise RuntimeError(
                f"CHANGELOG.md '### Breaking Changes' under '## [{version}]' must list concrete breaking items"
            )
        return b_body
    return ""

try:
    head_sha = git_out("rev-parse", "HEAD")
    baseline_path = root / "docs/api/semver-baseline.txt"
    if not baseline_path.is_file():
        raise RuntimeError("missing baseline file: docs/api/semver-baseline.txt")
    changelog_path = root / "CHANGELOG.md"
    if not changelog_path.is_file():
        raise RuntimeError("missing CHANGELOG.md")

    changelog_text = changelog_path.read_text(encoding="utf-8")
    current_ver = extract_workspace_version((root / "Cargo.toml").read_text(encoding="utf-8"))
    file_rev_raw, declared_ver = parse_baseline_text(
        baseline_path.read_text(encoding="utf-8"), "docs/api/semver-baseline.txt"
    )
    if not git_ok("rev-parse", "--verify", f"{file_rev_raw}^{{commit}}"):
        raise RuntimeError(f"baseline revision '{file_rev_raw}' not found in git history")
    file_rev = git_out("rev-parse", f"{file_rev_raw}^{{commit}}")

    if file_rev == head_sha:
        raise RuntimeError(
            f"SEMVER_GUARD_BLOCKED: docs/api/semver-baseline.txt points to HEAD ({head_sha}); "
            "self-comparison bypass is forbidden"
        )

    rev_cargo_ver = extract_workspace_version(git_out("show", f"{file_rev}:Cargo.toml"))
    if rev_cargo_ver != declared_ver:
        raise RuntimeError(
            f"semver-baseline.txt commit '{file_rev}' has Cargo.toml version '{rev_cargo_ver}' "
            f"!= declared baseline_version '{declared_ver}'"
        )
    check_changelog_section(changelog_text, declared_ver, require_breaking=False)

    # Detect if docs/api/semver-baseline.txt was modified anywhere across baseline_rev..HEAD, origin/main..HEAD, or working tree.
    prev_baseline_ref = None
    if event_name == "pull_request" and base_ref and git_ok("rev-parse", "--verify", f"origin/{base_ref}^{{commit}}"):
        prev_baseline_ref = f"origin/{base_ref}"
    else:
        if git_out("status", "--porcelain", "--", "docs/api/semver-baseline.txt", check=False):
            prev_baseline_ref = "HEAD"
        elif git_ok("rev-parse", "--verify", "origin/main^{commit}") and git_out(
            "diff", "--name-only", "origin/main", "HEAD", "--", "docs/api/semver-baseline.txt", check=False
        ):
            prev_baseline_ref = "origin/main"
        elif git_ok("rev-parse", "--verify", "HEAD~1^{commit}") and git_out(
            "diff", "--name-only", "HEAD~1", "HEAD", "--", "docs/api/semver-baseline.txt", check=False
        ):
            prev_baseline_ref = "HEAD~1"
        else:
            # Also scan any commit modifying docs/api/semver-baseline.txt since file_rev
            hist = git_out("log", "--format=%H", "--", "docs/api/semver-baseline.txt", check=False).splitlines()
            if len(hist) >= 2 and git_ok("merge-base", "--is-ancestor", file_rev, "HEAD"):
                for h in hist[1:]:
                    if git_ok("cat-file", "-e", f"{h}:docs/api/semver-baseline.txt"):
                        prev_raw_h, prev_ver_h = parse_baseline_text(
                            git_out("show", f"{h}:docs/api/semver-baseline.txt"),
                            f"{h}:docs/api/semver-baseline.txt",
                            allow_inferred_ver=True,
                        )
                        if prev_ver_h == declared_ver and git_out("rev-parse", f"{prev_raw_h}^{{commit}}") != file_rev:
                            raise RuntimeError(
                                f"SEMVER_GUARD_BLOCKED: historical in-place baseline advance within same version v{declared_ver} "
                                f"({prev_raw_h[:10]} -> {file_rev[:10]}) is forbidden"
                            )
                        break

    effective_rev = file_rev
    strategy = f"baseline-file (docs/api/semver-baseline.txt @ v{declared_ver})"

    if prev_baseline_ref and git_ok("cat-file", "-e", f"{prev_baseline_ref}:docs/api/semver-baseline.txt"):
        prev_raw, prev_ver = parse_baseline_text(
            git_out("show", f"{prev_baseline_ref}:docs/api/semver-baseline.txt"),
            f"{prev_baseline_ref}:docs/api/semver-baseline.txt",
        )
        prev_rev = git_out("rev-parse", f"{prev_raw}^{{commit}}")
        if prev_rev != file_rev or prev_ver != declared_ver:
            if declared_ver == prev_ver:
                raise RuntimeError(
                    f"SEMVER_GUARD_BLOCKED: in-place baseline advance within same version v{declared_ver} "
                    f"({prev_rev[:10]} -> {file_rev[:10]}) is forbidden"
                )
            if parse_semver(declared_ver) <= parse_semver(prev_ver):
                raise RuntimeError(
                    f"SEMVER_GUARD_BLOCKED: baseline_version rollback ({prev_ver} -> {declared_ver}) is forbidden"
                )
            check_changelog_section(changelog_text, declared_ver, require_breaking=True)
            # Non-bypass rule: ALWAYS check against the PREVIOUS baseline commit, never the newly edited baseline!
            effective_rev = prev_rev
            strategy = (
                f"non-bypass-prior-baseline ({prev_baseline_ref} v{prev_ver} -> v{declared_ver})"
            )

    if event_name == "pull_request" and base_ref:
        pr_ref = f"origin/{base_ref}"
        if not git_ok("rev-parse", "--verify", f"{pr_ref}^{{commit}}"):
            raise RuntimeError(f"pull request base ref '{pr_ref}' not found (ensure fetch-depth: 0)")
        effective_rev = git_out("rev-parse", f"{pr_ref}^{{commit}}")
        strategy = f"pr-base ({pr_ref})"
    else:
        latest_tag = git_out("describe", "--tags", "--abbrev=0", "--match", "v*", check=False)
        if latest_tag:
            tag_rev = git_out("rev-parse", f"{latest_tag}^{{commit}}")
            if tag_rev != head_sha:
                effective_rev = tag_rev
                strategy = f"latest-tag ({latest_tag})"

    base_ver = extract_workspace_version(git_out("show", f"{effective_rev}:Cargo.toml"))
    if parse_semver(current_ver) < parse_semver(base_ver):
        raise RuntimeError(
            f"SEMVER_GUARD_BLOCKED: workspace version regression {base_ver} -> {current_ver}"
        )

    breaking_crates = []
    if is_breaking_bump(base_ver, current_ver):
        b_body = check_changelog_section(changelog_text, current_ver, require_breaking=True)
        # Extract explicitly named crates in ### Breaking Changes (accepting both docx4-foo and docx4_foo)
        tokens = set(re.findall(r"\bdocx4(?:[-_][a-z0-9]+)?\b", b_body))
        breaking_crates = sorted({t.replace("_", "-") for t in tokens})
        if not breaking_crates:
            raise RuntimeError(
                f"CHANGELOG.md '### Breaking Changes' under '## [{current_ver}]' must explicitly name affected crates (e.g. docx4-model)"
            )
        rel_type = "scoped-major"
        strategy = f"{strategy} [breaking bump v{base_ver} -> v{current_ver}; major={','.join(breaking_crates)}]"
    else:
        rel_type = "minor"

    print(f"BASELINE_STRATEGY={shlex.quote(strategy)}")
    print(f"BASELINE_REV={shlex.quote(effective_rev)}")
    print(f"EFFECTIVE_RELEASE_TYPE={shlex.quote(rel_type)}")
    print(f"BREAKING_CRATES_CSV={shlex.quote(','.join(breaking_crates))}")
except Exception as exc:
    sys.stderr.write(f"ERROR: {exc}\n")
    sys.exit(1)
PY
)"
eval "$PLAN_ENV"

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
echo "effective_release_type=${EFFECTIVE_RELEASE_TYPE}"
echo "breaking_crates=${BREAKING_CRATES_CSV:-none}"

checked=0
minor_checked=0
major_checked=0
skipped=0

is_breaking_crate() {
  local target="$1"
  local csv=",${BREAKING_CRATES_CSV:-},"
  [[ "$csv" == *",${target},"* ]]
}

for entry in "${CRATE_LINES[@]}"; do
  IFS=$'\t' read -r crate manifest_rel <<< "$entry"
  crate_rel_type="minor"
  if [[ "$EFFECTIVE_RELEASE_TYPE" == "scoped-major" ]] && is_breaking_crate "$crate"; then
    crate_rel_type="major"
  fi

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
    cmd=(cargo semver-checks --package "$crate" --baseline-rev "$BASELINE_REV" --release-type "$crate_rel_type")
  fi

  if [[ "$PRINT_PLAN" -eq 1 ]]; then
    echo "PLAN [${source_mode}] ${crate} (${crate_rel_type}): ${cmd[*]}"
  else
    echo "CHECK [${source_mode}] ${crate} (${crate_rel_type}): ${cmd[*]}"
    "${cmd[@]}"
  fi
  checked=$((checked + 1))
  if [[ "$crate_rel_type" == "major" ]]; then
    major_checked=$((major_checked + 1))
  else
    minor_checked=$((minor_checked + 1))
  fi
done

if [[ "$PRINT_PLAN" -eq 1 ]]; then
  echo "SEMVER_PLAN=OK planned=${checked} minor_checked=${minor_checked} major_checked=${major_checked} skipped=${skipped}"
else
  echo "SEMVER_CHECKS=PASS checked=${checked} minor_checked=${minor_checked} major_checked=${major_checked} skipped=${skipped}"
fi
