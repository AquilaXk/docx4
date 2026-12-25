#!/usr/bin/env python3
"""Corpus Feature x Sample Coverage Matrix generator and validator for docx4.

Pure Python 3 stdlib (zero external packages). Scans all 453 SHA-256-pinned
fixtures listed in `tests/corpus/MANIFEST.sha256.tsv`, detects OOXML / `[MS-DOC]`
features present in each document, writes `docs/CORPUS_FEATURE_MATRIX.md` and
`docs/corpus-feature-matrix.json`, and validates minimum feature coverage.

Usage:
  python3 scripts/corpus_feature_matrix.py --update
  python3 scripts/corpus_feature_matrix.py --check
"""

from __future__ import annotations

import argparse
import json
import pathlib
import sys
import zipfile
from typing import Dict, List, Tuple

ROOT = pathlib.Path(__file__).resolve().parent.parent
MANIFEST_PATH = ROOT / "tests" / "corpus" / "MANIFEST.sha256.tsv"
OUT_MD = ROOT / "docs" / "CORPUS_FEATURE_MATRIX.md"
OUT_JSON = ROOT / "docs" / "corpus-feature-matrix.json"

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

# Minimum required corpus fixture counts per feature enforced by --check
MIN_FEATURE_COUNTS = {
    "tables": 40,
    "nested_tables": 3,
    "merged_cells": 10,
    "styles": 150,
    "numbering": 40,
    "headers": 20,
    "footers": 20,
    "footnotes": 5,
    "endnotes": 3,
    "comments": 5,
    "hyperlinks": 10,
    "fields": 15,
    "sdts": 5,
    "smarttags": 1,
    "drawings": 15,
    "images": 15,
    "charts": 3,
    "smartart": 1,
    "omml_math": 0,
    "tracked_changes": 5,
    "bookmarks": 20,
    "theme": 100,
    "encrypted_ooxml": 2,
    "doc_binary_cfb": 160,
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


def detect_features(suite: str, fname: str, raw: bytes) -> List[str]:
    feats: List[str] = []
    lower = fname.lower()
    is_cfb = raw.startswith(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1")

    if lower.endswith(".doc"):
        if is_cfb:
            feats.append("doc_binary_cfb")
        if (
            "clusterfuzz" in lower
            or "crash" in lower
            or lower in ("word2.doc", "testrobert_flaherty.doc")
            or not is_cfb
        ):
            feats.append("malformed_or_adversarial")
        return feats

    # .docx path
    if is_cfb:
        feats.append("encrypted_ooxml")
        return feats

    if (
        suite == "wordcraft_calibration" and not fname.startswith(("00-", "27-"))
    ) or any(
        tok in lower
        for tok in ("clusterfuzz", "crash-", "truncated", "deep-table-cell", "externalentity", "zero-length")
    ):
        feats.append("malformed_or_adversarial")

    try:
        with zipfile.ZipFile(ROOT / "tests" / "corpus" / suite / fname) as zf:
            names = set(zf.namelist())
            lower_names = {n.lower(): n for n in names}

            if "word/styles.xml" in lower_names:
                feats.append("styles")
            if "word/numbering.xml" in lower_names:
                feats.append("numbering")
            if any(n.startswith("word/header") and n.endswith(".xml") for n in lower_names):
                feats.append("headers")
            if any(n.startswith("word/footer") and n.endswith(".xml") for n in lower_names):
                feats.append("footers")
            if "word/footnotes.xml" in lower_names:
                feats.append("footnotes")
            if "word/endnotes.xml" in lower_names:
                feats.append("endnotes")
            if "word/comments.xml" in lower_names:
                feats.append("comments")
            if any(n.startswith("word/media/") for n in lower_names):
                feats.append("images")
            if any(n.startswith("word/charts/") and n.endswith(".xml") for n in lower_names):
                feats.append("charts")
            if any(n.startswith("word/diagrams/") and n.endswith(".xml") for n in lower_names):
                feats.append("smartart")
            if any(n.startswith("word/theme/") and n.endswith(".xml") for n in lower_names):
                feats.append("theme")

            # Scan main document + header/footer/note XML parts for inline/block features
            doc_xml = b""
            for cand in ("word/document.xml", "word/document2.xml"):
                if cand in lower_names:
                    doc_xml = zf.read(lower_names[cand])
                    break
            story_xml_parts = [doc_xml] if doc_xml else []
            for ln, orig_name in lower_names.items():
                if (
                    ln.startswith(("word/header", "word/footer"))
                    or ln in ("word/footnotes.xml", "word/endnotes.xml")
                ) and ln.endswith(".xml"):
                    story_xml_parts.append(zf.read(orig_name))
            combined_xml = b"\n".join(story_xml_parts)
            if combined_xml:
                if b"<w:tbl" in combined_xml:
                    feats.append("tables")
                    # Detect nested table inside w:tc
                    tc_pos = combined_xml.find(b"<w:tc")
                    if tc_pos != -1 and b"<w:tbl" in combined_xml[tc_pos:]:
                        depth = 0
                        nested = False
                        i = 0
                        n_len = len(combined_xml)
                        while i < n_len:
                            p_open = combined_xml.find(b"<w:tbl", i)
                            p_close = combined_xml.find(b"</w:tbl>", i)
                            if p_open == -1 and p_close == -1:
                                break
                            if p_open != -1 and (p_close == -1 or p_open < p_close):
                                nxt = combined_xml[p_open + 6 : p_open + 7]
                                if nxt in (b">", b" ", b"\t", b"\n", b"\r"):
                                    depth += 1
                                    if depth >= 2:
                                        nested = True
                                        break
                                i = p_open + 6
                            else:
                                depth = max(0, depth - 1)
                                i = p_close + 8
                        if nested:
                            feats.append("nested_tables")
                if b"<w:gridSpan" in combined_xml or b"<w:vMerge" in combined_xml:
                    feats.append("merged_cells")
                if b"<w:hyperlink" in combined_xml:
                    feats.append("hyperlinks")
                if b"<w:fldSimple" in combined_xml or b"<w:fldChar" in combined_xml or b"<w:instrText" in combined_xml:
                    feats.append("fields")
                if b"<w:sdt" in combined_xml:
                    feats.append("sdts")
                if b"<w:smartTag" in combined_xml:
                    feats.append("smarttags")
                if b"<w:drawing" in combined_xml or b"<w:pict" in combined_xml:
                    feats.append("drawings")
                if b"<m:oMath" in combined_xml:
                    feats.append("omml_math")
                if b"<w:ins" in combined_xml or b"<w:del" in combined_xml or b"<w:moveFrom" in combined_xml:
                    feats.append("tracked_changes")
                if b"<w:bookmarkStart" in combined_xml:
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
