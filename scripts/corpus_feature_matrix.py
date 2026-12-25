#!/usr/bin/env python3
"""Corpus Feature x Sample Coverage Matrix generator and validator for docx4.

Pure Python 3 stdlib (zero external packages). Scans all SHA-256-pinned
fixtures listed in `tests/corpus/MANIFEST.sha256.tsv`, detects OOXML / `[MS-DOC]`
features via strict XML element inspection (eliminating substring false positives,
empty separator-only note boilerplate, `_GoBack` cursor bookmarks, and malformed
calibration copies), writes `docs/CORPUS_FEATURE_MATRIX.md` and
`docs/corpus-feature-matrix.json`, and validates non-vacuous (`>= 1`) feature coverage.

Usage:
  python3 scripts/corpus_feature_matrix.py --update
  python3 scripts/corpus_feature_matrix.py --check
"""

from __future__ import annotations

import argparse
import json
import pathlib
import sys
import xml.etree.ElementTree as ET
import zipfile
from typing import Dict, List, Tuple

ROOT = pathlib.Path(__file__).resolve().parent.parent
MANIFEST_PATH = ROOT / "tests" / "corpus" / "MANIFEST.sha256.tsv"
OUT_MD = ROOT / "docs" / "CORPUS_FEATURE_MATRIX.md"
OUT_JSON = ROOT / "docs" / "corpus-feature-matrix.json"

W_NS = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
M_NS = "{http://schemas.openxmlformats.org/officeDocument/2006/math}"

FEATURES = [
    "tables",
    "nested_tables",
    "merged_cells",
    "styles",
    "numbering",
    "headers",
    "footers",
    "footnotes",
    "endnotes",
    "comments",
    "hyperlinks",
    "fields",
    "sdts",
    "smarttags",
    "drawings",
    "images",
    "charts",
    "smartart",
    "omml_math",
    "tracked_changes",
    "bookmarks",
    "theme",
    "encrypted_ooxml",
    "doc_binary_cfb",
    "malformed_or_adversarial",
]

# Minimum required corpus fixture counts per feature enforced by --check (all >= 1, zero vacuous gates)
MIN_FEATURE_COUNTS = {
    "tables": 40,
    "nested_tables": 3,
    "merged_cells": 10,
    "styles": 150,
    "numbering": 40,
    "headers": 20,
    "footers": 20,
    "footnotes": 5,
    "endnotes": 2,
    "comments": 5,
    "hyperlinks": 10,
    "fields": 15,
    "sdts": 10,
    "smarttags": 1,
    "drawings": 20,
    "images": 20,
    "charts": 3,
    "smartart": 1,
    "omml_math": 1,
    "tracked_changes": 10,
    "bookmarks": 15,
    "theme": 100,
    "encrypted_ooxml": 2,
    "doc_binary_cfb": 155,
    "malformed_or_adversarial": 20,
}


def load_manifest() -> List[Tuple[str, str, int, str, str]]:
    rows = []
    for idx, line in enumerate(MANIFEST_PATH.read_text(encoding="utf-8").splitlines(), 1):
        if idx == 1 or not line.strip():
            continue
        cols = line.split("\t")
        if len(cols) != 6:
            raise ValueError(f"Malformed manifest row {idx}: {line}")
        rows.append((cols[0], cols[1], int(cols[2]), cols[3], cols[4]))
    return rows


def _parse_xml(raw: bytes) -> ET.Element | None:
    try:
        return ET.fromstring(raw)
    except ET.ParseError:
        return None


def _has_real_story_content(root: ET.Element) -> bool:
    content_tags = {
        f"{W_NS}t",
        f"{W_NS}drawing",
        f"{W_NS}pict",
        f"{W_NS}tbl",
        f"{W_NS}fldSimple",
        f"{W_NS}instrText",
    }
    return any(el.tag in content_tags for el in root.iter())


def detect_features(suite: str, fname: str, raw: bytes) -> List[str]:
    feats: List[str] = []
    lower = fname.lower()
    is_cfb = raw.startswith(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1")

    if lower.endswith(".doc"):
        if (
            "clusterfuzz" in lower
            or "crash" in lower
            or lower in ("word2.doc", "testrobert_flaherty.doc")
            or not is_cfb
        ):
            feats.append("malformed_or_adversarial")
        elif is_cfb:
            feats.append("doc_binary_cfb")
        return feats

    # .docx path
    if is_cfb:
        feats.append("encrypted_ooxml")
        return feats

    is_malformed = (
        suite == "wordcraft_calibration" and not fname.startswith(("00-", "27-"))
    ) or any(
        tok in lower
        for tok in (
            "clusterfuzz",
            "crash-",
            "truncated",
            "deep-table-cell",
            "externalentity",
            "zero-length",
            "bug65649",
        )
    )
    if is_malformed:
        return ["malformed_or_adversarial"]

    try:
        with zipfile.ZipFile(ROOT / "tests" / "corpus" / suite / fname) as zf:
            names = set(zf.namelist())
            lower_names = {n.lower(): n for n in names}

            if "word/styles.xml" in lower_names:
                if _parse_xml(zf.read(lower_names["word/styles.xml"])) is not None:
                    feats.append("styles")
            if "word/numbering.xml" in lower_names:
                nroot = _parse_xml(zf.read(lower_names["word/numbering.xml"]))
                if nroot is not None and nroot.find(f".//{W_NS}num") is not None:
                    feats.append("numbering")

            for ln, orig_name in lower_names.items():
                if ln.startswith("word/header") and ln.endswith(".xml"):
                    hroot = _parse_xml(zf.read(orig_name))
                    if hroot is not None and _has_real_story_content(hroot):
                        feats.append("headers")
                elif ln.startswith("word/footer") and ln.endswith(".xml"):
                    froot = _parse_xml(zf.read(orig_name))
                    if froot is not None and _has_real_story_content(froot):
                        feats.append("footers")

            if "word/footnotes.xml" in lower_names:
                fn_root = _parse_xml(zf.read(lower_names["word/footnotes.xml"]))
                if fn_root is not None and any(
                    fn.attrib.get(f"{W_NS}type")
                    not in ("separator", "continuationSeparator", "continuationNotice")
                    for fn in fn_root.findall(f".//{W_NS}footnote")
                ):
                    feats.append("footnotes")

            if "word/endnotes.xml" in lower_names:
                en_root = _parse_xml(zf.read(lower_names["word/endnotes.xml"]))
                if en_root is not None and any(
                    en.attrib.get(f"{W_NS}type")
                    not in ("separator", "continuationSeparator", "continuationNotice")
                    for en in en_root.findall(f".//{W_NS}endnote")
                ):
                    feats.append("endnotes")

            if "word/comments.xml" in lower_names:
                croot = _parse_xml(zf.read(lower_names["word/comments.xml"]))
                if croot is not None and croot.find(f".//{W_NS}comment") is not None:
                    feats.append("comments")

            if any(n.startswith("word/media/") for n in lower_names):
                feats.append("images")
            if any(n.startswith("word/charts/") and n.endswith(".xml") for n in lower_names):
                feats.append("charts")
            if any(n.startswith("word/diagrams/") and n.endswith(".xml") for n in lower_names):
                feats.append("smartart")
            if any(n.startswith("word/theme/") and n.endswith(".xml") for n in lower_names):
                feats.append("theme")

            # Parse main document + header/footer/note XML parts via real XML DOM
            story_parts: List[str] = []
            for cand in ("word/document.xml", "word/document2.xml"):
                if cand in lower_names:
                    story_parts.append(lower_names[cand])
                    break
            for ln, orig_name in lower_names.items():
                if (
                    ln.startswith(("word/header", "word/footer"))
                    or ln in ("word/footnotes.xml", "word/endnotes.xml")
                ) and ln.endswith(".xml"):
                    story_parts.append(orig_name)

            for part_name in story_parts:
                root_el = _parse_xml(zf.read(part_name))
                if root_el is None:
                    continue
                tbls = root_el.findall(f".//{W_NS}tbl")
                if tbls:
                    feats.append("tables")
                    if any(t.find(f".//{W_NS}tc//{W_NS}tbl") is not None for t in tbls):
                        feats.append("nested_tables")
                if (
                    root_el.find(f".//{W_NS}gridSpan") is not None
                    or root_el.find(f".//{W_NS}vMerge") is not None
                ):
                    feats.append("merged_cells")
                if root_el.find(f".//{W_NS}hyperlink") is not None:
                    feats.append("hyperlinks")
                if (
                    root_el.find(f".//{W_NS}fldSimple") is not None
                    or root_el.find(f".//{W_NS}fldChar") is not None
                    or root_el.find(f".//{W_NS}instrText") is not None
                ):
                    feats.append("fields")
                if root_el.find(f".//{W_NS}sdt") is not None:
                    feats.append("sdts")
                if root_el.find(f".//{W_NS}smartTag") is not None:
                    feats.append("smarttags")
                if (
                    root_el.find(f".//{W_NS}drawing") is not None
                    or root_el.find(f".//{W_NS}pict") is not None
                ):
                    feats.append("drawings")
                if (
                    root_el.find(f".//{M_NS}oMath") is not None
                    or root_el.find(f".//{M_NS}oMathPara") is not None
                ):
                    feats.append("omml_math")
                if (
                    root_el.find(f".//{W_NS}ins") is not None
                    or root_el.find(f".//{W_NS}del") is not None
                    or root_el.find(f".//{W_NS}moveFrom") is not None
                ):
                    feats.append("tracked_changes")
                if any(
                    bm.attrib.get(f"{W_NS}name") != "_GoBack"
                    for bm in root_el.findall(f".//{W_NS}bookmarkStart")
                ):
                    feats.append("bookmarks")
    except (zipfile.BadZipFile, OSError, KeyError):
        if "malformed_or_adversarial" not in feats:
            feats.append("malformed_or_adversarial")

    return sorted(set(feats))


def build_matrix() -> Dict[str, object]:
    rows = load_manifest()
    by_feature: Dict[str, List[str]] = {f: [] for f in FEATURES}
    by_suite: Dict[str, int] = {}
    samples = []

    for suite, fname, size, _sha, lic in rows:
        rel = f"{suite}/{fname}"
        raw = (ROOT / "tests" / "corpus" / suite / fname).read_bytes()
        feats = detect_features(suite, fname, raw)
        by_suite[suite] = by_suite.get(suite, 0) + 1
        for f in feats:
            by_feature[f].append(rel)
        samples.append(
            {
                "suite": suite,
                "file": fname,
                "bytes": size,
                "license": lic,
                "features": feats,
            }
        )

    counts = {f: len(by_feature[f]) for f in FEATURES}
    examples = {f: by_feature[f][:5] for f in FEATURES}
    return {
        "total_fixtures": len(rows),
        "suites": dict(sorted(by_suite.items())),
        "feature_counts": counts,
        "feature_samples_preview": examples,
        "samples": samples,
    }


def render_markdown(matrix: Dict[str, object]) -> str:
    counts: Dict[str, int] = matrix["feature_counts"]  # type: ignore[assignment]
    examples: Dict[str, List[str]] = matrix["feature_samples_preview"]  # type: ignore[assignment]
    suites: Dict[str, int] = matrix["suites"]  # type: ignore[assignment]

    lines = [
        "# docx4 Corpus Feature x Sample Coverage Matrix",
        "",
        f"Generated from `tests/corpus/MANIFEST.sha256.tsv` (**{matrix['total_fixtures']}** SHA-256-pinned permissive fixtures).",
        "",
        "## Corpus Suites",
        "",
        "| Suite | Fixtures |",
        "| :--- | ---: |",
    ]
    for s, cnt in suites.items():
        lines.append(f"| `{s}` | {cnt} |")

    lines.extend(
        [
            "",
            "## Feature Coverage Matrix",
            "",
            "| Feature | Fixtures | Min Gate | Status | Representative Samples |",
            "| :--- | ---: | ---: | :---: | :--- |",
        ]
    )
    for feat in FEATURES:
        cnt = counts[feat]
        floor = MIN_FEATURE_COUNTS[feat]
        status = "PASS" if cnt >= floor else "FAIL"
        ex = ", ".join(f"`{p}`" for p in examples[feat][:3]) or "—"
        lines.append(f"| `{feat}` | {cnt} | >= {floor} | {status} | {ex} |")

    lines.append("")
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate or validate docx4 corpus feature matrix.")
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--update", action="store_true", help="Write docs/CORPUS_FEATURE_MATRIX.md and JSON")
    group.add_argument("--check", action="store_true", help="Validate feature floors and doc synchronization")
    args = parser.parse_args()

    matrix = build_matrix()
    md = render_markdown(matrix)
    json_text = json.dumps(matrix, indent=2) + "\n"

    counts: Dict[str, int] = matrix["feature_counts"]  # type: ignore[assignment]
    floor_errors = [
        f"feature '{feat}' has {counts[feat]} fixtures < minimum {floor}"
        for feat, floor in MIN_FEATURE_COUNTS.items()
        if counts[feat] < floor
    ]

    if args.update:
        OUT_MD.write_text(md, encoding="utf-8", newline="\n")
        OUT_JSON.write_text(json_text, encoding="utf-8", newline="\n")
        print(
            f"CORPUS_FEATURE_MATRIX=UPDATED fixtures={matrix['total_fixtures']} "
            f"features={len(FEATURES)} floor_errors={len(floor_errors)}"
        )
        if floor_errors:
            for e in floor_errors:
                print(f"FAIL: {e}", file=sys.stderr)
            return 1
        return 0

    if floor_errors:
        for e in floor_errors:
            print(f"FAIL: {e}", file=sys.stderr)
        return 1

    if not OUT_MD.is_file() or not OUT_JSON.is_file():
        print("FAIL: missing docs/CORPUS_FEATURE_MATRIX.md or docs/corpus-feature-matrix.json", file=sys.stderr)
        return 1

    if OUT_MD.read_text(encoding="utf-8") != md or OUT_JSON.read_text(encoding="utf-8") != json_text:
        print(
            "FAIL: corpus feature matrix drift detected; run `python3 scripts/corpus_feature_matrix.py --update`",
            file=sys.stderr,
        )
        return 1

    print(
        f"CORPUS_FEATURE_MATRIX=PASS fixtures={matrix['total_fixtures']} features={len(FEATURES)}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
