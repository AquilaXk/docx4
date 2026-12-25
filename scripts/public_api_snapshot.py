#!/usr/bin/env python3
"""Deterministic Public API Snapshot & CI Guard for docx4.

Generates and checks `docs/api/public-api.snapshot.txt` using rustdoc JSON
across all publishable library crates in the workspace (Python 3 stdlib only).

Usage:
  python3 scripts/public_api_snapshot.py --update
  python3 scripts/public_api_snapshot.py --check
"""

from __future__ import annotations

import argparse
import difflib
import json
import os
import pathlib
import subprocess
import sys
from typing import Any, Dict, List, Set, Tuple

ROOT = pathlib.Path(__file__).resolve().parent.parent
SNAPSHOT_PATH = ROOT / "docs" / "api" / "public-api.snapshot.txt"
FACADE_CRATE = "docx4"


def run_cargo_metadata() -> Dict[str, Any]:
    out = subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        cwd=str(ROOT),
        text=True,
    )
    return json.loads(out)


def classify_crates(
    meta: Dict[str, Any],
) -> Tuple[str, List[Tuple[str, str]], List[str]]:
    """Return (workspace_version, publishable_lib_crates[(pkg_name, lib_name)], publish_false_names)."""
    publishable: List[Tuple[str, str]] = []
    unpublished: List[str] = []
    workspace_version = ""

    for pkg in meta.get("packages", []):
        name = pkg["name"]
        if name == FACADE_CRATE:
            workspace_version = pkg["version"]
        elif not workspace_version:
            workspace_version = pkg["version"]

        pub = pkg.get("publish")
        if pub is not None and len(pub) == 0:
            unpublished.append(name)
            continue

        lib_target = None
        for tgt in pkg.get("targets", []):
            kinds = set(tgt.get("kind", []))
            if "lib" in kinds or "rlib" in kinds or "proc-macro" in kinds:
                lib_target = tgt["name"]
                break
        if lib_target is not None:
            publishable.append((name, lib_target))

    # Facade crate first, then publishable subcrates sorted alphabetically.
    publishable.sort(key=lambda pair: (0 if pair[0] == FACADE_CRATE else 1, pair[0]))
    unpublished.sort()
    return workspace_version, publishable, unpublished


def has_doc_hidden(attrs: Any) -> bool:
    if not isinstance(attrs, list):
        return False
    for attr in attrs:
        if isinstance(attr, str):
            norm = attr.replace(" ", "")
            if "doc(hidden)" in norm or norm == "doc_hidden":
                return True
        elif isinstance(attr, dict):
            other = attr.get("other")
            if isinstance(other, str) and "doc(hidden)" in other.replace(" ", ""):
                return True
            doc = attr.get("doc")
            if doc == "hidden":
                return True
            if isinstance(doc, dict) and doc.get("hidden") is True:
                return True
            if isinstance(doc, list) and "hidden" in doc:
                return True
            if "doc(hidden)" in json.dumps(attr, sort_keys=True).replace(" ", ""):
                return True
    return False


def has_non_exhaustive(attrs: Any) -> bool:
    if not isinstance(attrs, list):
        return False
    for attr in attrs:
        if isinstance(attr, str):
            if "non_exhaustive" in attr:
                return True
        elif isinstance(attr, dict):
            if "non_exhaustive" in attr:
                return True
            other = attr.get("other")
            if isinstance(other, str) and "non_exhaustive" in other:
                return True
    return False


def is_public(item: Dict[str, Any]) -> bool:
    return item.get("visibility") == "public"


def qual(mod_path: str, name: str) -> str:
    return f"{mod_path}::{name}" if mod_path else name


def collect_inherent_impl_items(
    index: Dict[str, Dict[str, Any]],
    type_qual: str,
    impl_ids: Any,
    out: Set[str],
) -> None:
    if not isinstance(impl_ids, list):
        return
    for impl_id in impl_ids:
        imp = index.get(str(impl_id))
        if not isinstance(imp, dict):
            continue
        imp_inner = imp.get("inner", {}).get("impl")
        if not isinstance(imp_inner, dict):
            continue
        # Exclude trait impls, std blanket impls, and synthetic/auto impls.
        if imp_inner.get("trait") is not None:
            continue
        if imp_inner.get("blanket_impl") is not None:
            continue
        if imp_inner.get("is_synthetic") is True:
            continue

        for mid in imp_inner.get("items", []):
            member = index.get(str(mid))
            if not isinstance(member, dict):
                continue
            if not is_public(member) or has_doc_hidden(member.get("attrs")):
                continue
            mname = member.get("name")
            if not mname:
                continue
            minner = member.get("inner", {})
            if not isinstance(minner, dict):
                continue
            if "function" in minner:
                out.add(f"pub fn {type_qual}::{mname}")
            elif "assoc_const" in minner:
                out.add(f"pub const {type_qual}::{mname}")
            elif "assoc_type" in minner:
                out.add(f"pub type {type_qual}::{mname}")


def format_struct_fields(index: Dict[str, Dict[str, Any]], struct_inner: Dict[str, Any]) -> str:
    kind = struct_inner.get("kind")
    if isinstance(kind, dict) and "plain" in kind:
        plain = kind["plain"]
        pub_fields: List[str] = []
        for fid in plain.get("fields", []):
            fld = index.get(str(fid))
            if not isinstance(fld, dict):
                continue
            if is_public(fld) and not has_doc_hidden(fld.get("attrs")):
                fname = fld.get("name")
                if fname:
                    pub_fields.append(fname)
        pub_fields.sort()
        if pub_fields:
            return " { " + ", ".join(pub_fields) + " }"
        if plain.get("has_stripped_fields"):
            return " { .. }"
        return " {}"
    if isinstance(kind, dict) and "tuple" in kind:
        pub_indices: List[str] = []
        has_private = False
        for idx, fid in enumerate(kind["tuple"]):
            if fid is None:
                has_private = True
                continue
            fld = index.get(str(fid))
            if isinstance(fld, dict) and is_public(fld) and not has_doc_hidden(fld.get("attrs")):
                pub_indices.append(str(idx))
            else:
                has_private = True
        if pub_indices:
            suffix = ", .." if has_private else ""
            return f"({', '.join(pub_indices)}{suffix})"
        return "(..)" if has_private else "()"
    return ""


def format_enum_variants(index: Dict[str, Dict[str, Any]], enum_inner: Dict[str, Any]) -> str:
    variants: List[str] = []
    for vid in enum_inner.get("variants", []):
        var = index.get(str(vid))
        if not isinstance(var, dict):
            continue
        if has_doc_hidden(var.get("attrs")):
            continue
        vname = var.get("name")
        if vname:
            variants.append(vname)
    variants.sort()
    if variants:
        return " { " + ", ".join(variants) + " }"
    return " {}"


def format_trait_items(index: Dict[str, Dict[str, Any]], trait_inner: Dict[str, Any]) -> str:
    items: List[str] = []
    for tid in trait_inner.get("items", []):
        ti = index.get(str(tid))
        if not isinstance(ti, dict):
            continue
        if has_doc_hidden(ti.get("attrs")):
            continue
        tname = ti.get("name")
        if not tname:
            continue
        tinner = ti.get("inner", {})
        if not isinstance(tinner, dict):
            continue
        if "function" in tinner:
            items.append(f"fn {tname}")
        elif "assoc_type" in tinner:
            items.append(f"type {tname}")
        elif "assoc_const" in tinner:
            items.append(f"const {tname}")
        else:
            items.append(tname)
    items.sort()
    if items:
        return " { " + ", ".join(items) + " }"
    return " {}"


def extract_crate_api(doc_json: Dict[str, Any]) -> Tuple[int, List[str]]:
    """Return (root_export_count, sorted_public_api_lines)."""
    index: Dict[str, Dict[str, Any]] = doc_json.get("index", {})
    root_id = str(doc_json["root"])
    root_item = index.get(root_id)
    if not isinstance(root_item, dict):
        raise RuntimeError(f"rustdoc JSON missing root item {root_id}")

    lines: Set[str] = set()
    visited_mods: Set[str] = set()
    root_export_count = 0

    def walk_module(mod_id: str, mod_path: str) -> None:
        nonlocal root_export_count
        if mod_id in visited_mods:
            return
        visited_mods.add(mod_id)

        mod_item = index.get(mod_id)
        if not isinstance(mod_item, dict):
            return
        mod_inner = mod_item.get("inner", {}).get("module")
        if not isinstance(mod_inner, dict):
            return

        for child_id in mod_inner.get("items", []):
            cid = str(child_id)
            child = index.get(cid)
            if not isinstance(child, dict):
                continue
            if not is_public(child) or has_doc_hidden(child.get("attrs")):
                continue
            inner = child.get("inner", {})
            if not isinstance(inner, dict):
                continue

            counted = False
            if "module" in inner:
                name = child.get("name")
                if name:
                    full = qual(mod_path, name)
                    lines.add(f"pub mod {full}")
                    counted = True
                    walk_module(cid, full)
            elif "use" in inner:
                u = inner["use"]
                source = u.get("source", "")
                alias = u.get("name", "")
                is_glob = bool(u.get("is_glob", False))
                if is_glob:
                    prefix = f"{mod_path}::" if mod_path else ""
                    lines.add(f"pub use {prefix}{source}::*")
                    counted = True
                else:
                    target = alias or (source.rsplit("::", 1)[-1] if source else "")
                    if target:
                        lines.add(f"pub use {qual(mod_path, target)} = {source}")
                        counted = True
            elif "struct" in inner:
                name = child.get("name")
                if name:
                    full = qual(mod_path, name)
                    ne = " #[non_exhaustive]" if has_non_exhaustive(child.get("attrs")) else ""
                    fields = format_struct_fields(index, inner["struct"])
                    lines.add(f"pub struct {full}{ne}{fields}")
                    collect_inherent_impl_items(index, full, inner["struct"].get("impls"), lines)
                    counted = True
            elif "enum" in inner:
                name = child.get("name")
                if name:
                    full = qual(mod_path, name)
                    ne = " #[non_exhaustive]" if has_non_exhaustive(child.get("attrs")) else ""
                    variants = format_enum_variants(index, inner["enum"])
                    lines.add(f"pub enum {full}{ne}{variants}")
                    collect_inherent_impl_items(index, full, inner["enum"].get("impls"), lines)
                    counted = True
            elif "union" in inner:
                name = child.get("name")
                if name:
                    full = qual(mod_path, name)
                    ne = " #[non_exhaustive]" if has_non_exhaustive(child.get("attrs")) else ""
                    lines.add(f"pub union {full}{ne}")
                    collect_inherent_impl_items(index, full, inner["union"].get("impls"), lines)
                    counted = True
            elif "trait" in inner:
                name = child.get("name")
                if name:
                    full = qual(mod_path, name)
                    trait_items = format_trait_items(index, inner["trait"])
                    lines.add(f"pub trait {full}{trait_items}")
                    counted = True
            elif "function" in inner:
                name = child.get("name")
                if name:
                    lines.add(f"pub fn {qual(mod_path, name)}")
                    counted = True
            elif "type_alias" in inner:
                name = child.get("name")
                if name:
                    lines.add(f"pub type {qual(mod_path, name)}")
                    counted = True
            elif "constant" in inner:
                name = child.get("name")
                if name:
                    lines.add(f"pub const {qual(mod_path, name)}")
                    counted = True
            elif "static" in inner:
                name = child.get("name")
                if name:
                    lines.add(f"pub static {qual(mod_path, name)}")
                    counted = True
            elif "macro" in inner or "proc_macro" in inner:
                name = child.get("name")
                if name:
                    lines.add(f"pub macro {qual(mod_path, name)}")
                    counted = True

            if counted and mod_path == "":
                root_export_count += 1

    walk_module(root_id, "")
    return root_export_count, sorted(lines)


def generate_rustdoc_json(pkg_name: str, lib_name: str, target_dir: pathlib.Path) -> Dict[str, Any]:
    env = os.environ.copy()
    env["RUSTC_BOOTSTRAP"] = "1"
    cmd = [
        "cargo",
        "rustdoc",
        "--locked",
        "--quiet",
        "--lib",
        "-p",
        pkg_name,
        "--no-default-features",
        "--",
        "-Z",
        "unstable-options",
        "--output-format",
        "json",
    ]
    proc = subprocess.run(cmd, cwd=str(ROOT), env=env, capture_output=True, text=True)
    if proc.returncode != 0:
        sys.stderr.write(f"ERROR: rustdoc JSON failed for {pkg_name}:\n{proc.stderr}\n")
        raise SystemExit(proc.returncode)

    json_path = target_dir / "doc" / f"{lib_name.replace('-', '_')}.json"
    if not json_path.is_file():
        raise RuntimeError(f"Expected rustdoc JSON not found: {json_path}")
    return json.loads(json_path.read_text(encoding="utf-8"))


def build_snapshot() -> Tuple[str, Dict[str, Any]]:
    meta = run_cargo_metadata()
    target_dir = pathlib.Path(meta["target_directory"])
    ws_version, publishable, unpublished = classify_crates(meta)

    sections: List[Tuple[str, List[str]]] = []
    facade_root_exports = 0
    total_items = 0

    for pkg_name, lib_name in publishable:
        doc_json = generate_rustdoc_json(pkg_name, lib_name, target_dir)
        root_exports, api_lines = extract_crate_api(doc_json)
        if pkg_name == FACADE_CRATE:
            facade_root_exports = root_exports
        total_items += len(api_lines)
        sections.append((pkg_name, api_lines))

    out: List[str] = [
        "# docx4 Public API Snapshot",
        "# Generated by: python3 scripts/public_api_snapshot.py --update",
        f"# workspace_version: {ws_version}",
        f"# publishable_library_crates: {len(publishable)}",
        f"# publish_false_crates: {', '.join(unpublished) if unpublished else '(none)'}",
        f"# facade_root_exports ({FACADE_CRATE}): {facade_root_exports}",
        f"# total_public_items: {total_items}",
        "",
    ]

    for pkg_name, api_lines in sections:
        out.append(f"## crate {pkg_name} ({len(api_lines)} items)")
        out.extend(api_lines)
        out.append("")

    stats = {
        "workspace_version": ws_version,
        "publishable_crates": len(publishable),
        "publish_false_crates": unpublished,
        "facade_root_exports": facade_root_exports,
        "total_public_items": total_items,
    }
    return "\n".join(out), stats


def main(argv: List[str]) -> int:
    parser = argparse.ArgumentParser(description="Generate or verify docx4 public API snapshot.")
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--update", action="store_true", help="Regenerate docs/api/public-api.snapshot.txt")
    group.add_argument("--check", action="store_true", help="Verify docs/api/public-api.snapshot.txt is up to date")
    args = parser.parse_args(argv)

    snapshot_text, stats = build_snapshot()

    if args.update:
        SNAPSHOT_PATH.parent.mkdir(parents=True, exist_ok=True)
        SNAPSHOT_PATH.write_text(snapshot_text, encoding="utf-8", newline="\n")
        print(
            f"PUBLIC_API_SNAPSHOT=UPDATED path={SNAPSHOT_PATH.relative_to(ROOT)} "
            f"crates={stats['publishable_crates']} facade_root_exports={stats['facade_root_exports']} "
            f"total_items={stats['total_public_items']} publish_false={','.join(stats['publish_false_crates'])}"
        )
        return 0

    if not SNAPSHOT_PATH.is_file():
        sys.stderr.write(
            f"ERROR: Missing snapshot file {SNAPSHOT_PATH.relative_to(ROOT)}.\n"
            "Run: python3 scripts/public_api_snapshot.py --update\n"
        )
        return 1

    existing = SNAPSHOT_PATH.read_text(encoding="utf-8")
    if existing == snapshot_text:
        print(
            f"PUBLIC_API_SNAPSHOT=PASS path={SNAPSHOT_PATH.relative_to(ROOT)} "
            f"crates={stats['publishable_crates']} facade_root_exports={stats['facade_root_exports']} "
            f"total_items={stats['total_public_items']}"
        )
        return 0

    diff = list(
        difflib.unified_diff(
            existing.splitlines(),
            snapshot_text.splitlines(),
            fromfile=f"a/{SNAPSHOT_PATH.relative_to(ROOT)}",
            tofile=f"b/{SNAPSHOT_PATH.relative_to(ROOT)}",
            lineterm="",
            n=2,
        )
    )
    max_lines = 120
    sys.stderr.write("ERROR: Public API snapshot drift detected.\n")
    for line in diff[:max_lines]:
        sys.stderr.write(line + "\n")
    if len(diff) > max_lines:
        sys.stderr.write(f"... ({len(diff) - max_lines} more diff lines truncated)\n")
    sys.stderr.write("\nIf the public API change is intentional, refresh the snapshot with:\n")
    sys.stderr.write("  python3 scripts/public_api_snapshot.py --update\n")
    return 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
