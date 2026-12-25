#!/usr/bin/env python3
"""Corpus Roundtrip Verification: Canonical XML Diff + External Headless Reopen.

Pure Python 3 stdlib (zero external packages). For a stratified set of real
corpus `.docx` and `.doc` fixtures:
  1. Roundtrips via `docx4 convert <in> <saved.docx>`.
  2. Runs canonical XML structural diff across OPC XML parts (for `.docx`).
  3. Reopens BOTH original and roundtripped `.docx` with `soffice --headless --convert-to pdf`
     in isolated profiles, verifying zero corruption (exit 0, valid `%PDF-` header)
     and exact page-count preservation (`pdftoppm` / `pdfinfo`).
"""

from __future__ import annotations

import argparse
import concurrent.futures
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from typing import Dict, List, Optional, Tuple

DEFAULT_RT_DOCS = [
    "tests/corpus/docx4_cleanroom/omml_equations.docx",
    "tests/corpus/poi_word_samples/61745.docx",
    "tests/corpus/poi_word_samples/chartex.docx",
    "tests/corpus/poi_word_samples/DiffFirstPageHeadFoot.docx",
    "tests/corpus/poi_word_samples/FancyFoot.docx",
    "tests/corpus/poi_word_samples/Headers.docx",
    "tests/corpus/poi_word_samples/ComplexNumberedLists.docx",
    "tests/corpus/poi_word_samples/heading123.docx",
    "tests/corpus/poi_word_samples/footnotes.docx",
    "tests/corpus/poi_word_samples/testComment.docx",
    "tests/corpus/poi_word_samples/FldSimple.docx",
    "tests/corpus/poi_word_samples/TestTableCellAlign.docx",
    "tests/corpus/poi_word_samples/WithTabs.docx",
    "tests/corpus/word_real_samples/spec_shp-inline-shape-access.docx",
    "tests/corpus/word_real_samples/unit_having-images.docx",
    "tests/corpus/word_real_samples/spec_tbl-props.docx",
    "tests/corpus/word_real_samples/spec_par-hyperlinks.docx",
    "tests/corpus/word_real_samples/spec_txt-font-props.docx",
    "tests/corpus/docx_rs_samples/fixtures__insert_table__insert_table.docx",
    "tests/corpus/docx_rs_samples/fixtures__table_border__table_border.docx",
    "tests/corpus/docx_rs_samples/fixtures__nested_table__nested_table.docx",
    "tests/corpus/apache_poi_doc/Lists.doc",
    "tests/corpus/apache_poi_doc/47304.doc",
    "tests/corpus/apache_poi_doc/56880.doc",
    "tests/corpus/apache_poi_doc/Bug44603.doc",
    "tests/corpus/apache_poi_doc/simple-table.doc",
    "tests/corpus/apache_poi_doc/simple-list.doc",
]


def find_executable(candidates: List[str]) -> Optional[str]:
    for cand in candidates:
        found = shutil.which(cand)
        if found:
            return found
    for extra_dir in ("/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"):
        for cand in candidates:
            p = pathlib.Path(extra_dir) / cand
            if p.is_file() and os.access(p, os.X_OK):
                return str(p)
    return None


def canonical_element_tuple(el: ET.Element) -> Tuple[object, ...]:
    attrs = tuple(sorted(el.attrib.items()))
    text = (el.text or "") if el.tag.endswith("}t") or el.tag.endswith("}instrText") or el.tag.endswith("}delText") else (el.text or "").strip()
    children = tuple(canonical_element_tuple(c) for c in el)
    return (el.tag, attrs, text, children)


def canonical_xml_diff_docx(orig_path: pathlib.Path, saved_path: pathlib.Path) -> List[str]:
    """Compare all shared XML parts structurally between original and saved .docx."""
    errors: List[str] = []
    with zipfile.ZipFile(orig_path) as z_orig, zipfile.ZipFile(saved_path) as z_saved:
        orig_names = {n for n in z_orig.namelist() if n.endswith(".xml") or n.endswith(".rels")}
        saved_names = {n for n in z_saved.namelist() if n.endswith(".xml") or n.endswith(".rels")}
        missing = sorted(orig_names - saved_names)
        if missing:
            errors.append(f"missing XML parts after save: {missing}")
        for part in sorted(orig_names & saved_names):
            try:
                root_a = ET.fromstring(z_orig.read(part))
                root_b = ET.fromstring(z_saved.read(part))
            except ET.ParseError as exc:
                errors.append(f"XML parse error in {part}: {exc}")
                continue
            # Untouched auxiliary parts must be canonically identical
            if part not in (
                "[Content_Types].xml",
                "word/document.xml",
                "word/settings.xml",
                "word/styles.xml",
                "word/numbering.xml",
            ) and not part.endswith(".rels"):
                if canonical_element_tuple(root_a) != canonical_element_tuple(root_b):
                    errors.append(f"canonical XML drift in untouched part {part}")
            else:
                # Core parts must preserve root tag and exact concatenated text content
                if root_a.tag != root_b.tag:
                    errors.append(f"root tag mismatch in {part}: {root_a.tag} vs {root_b.tag}")
                if part == "word/document.xml":
                    txt_a = "".join(root_a.itertext())
                    txt_b = "".join(root_b.itertext())
                    if txt_a != txt_b:
                        errors.append(
                            f"word/document.xml text drift: orig_len={len(txt_a)} vs saved_len={len(txt_b)}"
                        )
    return errors


def count_pdf_pages(pdf_path: pathlib.Path, pdfinfo: Optional[str]) -> int:
    data = pdf_path.read_bytes()
    if not data.startswith(b"%PDF-"):
        raise RuntimeError(f"invalid PDF header in {pdf_path}")
    if pdfinfo:
        proc = subprocess.run([pdfinfo, str(pdf_path)], capture_output=True, text=True, check=True)
        m = re.search(r"^Pages:\s+(\d+)", proc.stdout, flags=re.M)
        if m:
            return int(m.group(1))
    # Fallback heuristic from PDF /Type /Page objects
    return max(len(re.findall(rb"/Type\s*/Page\b(?!s)", data)), 1)


def soffice_to_pdf(soffice: str, doc_path: pathlib.Path, out_dir: pathlib.Path, profile_dir: pathlib.Path) -> pathlib.Path:
    out_dir.mkdir(parents=True, exist_ok=True)
    profile_dir.mkdir(parents=True, exist_ok=True)
    proc = subprocess.run(
        [
            soffice,
            "--headless",
            "--nologo",
            "--nodefault",
            "--norestore",
            f"-env:UserInstallation=file://{profile_dir}",
            "--convert-to",
            "pdf",
            "--outdir",
            str(out_dir),
            str(doc_path),
        ],
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"soffice failed ({proc.returncode}) on {doc_path}: {proc.stderr.strip()}"
        )
    pdfs = sorted(out_dir.glob("*.pdf"))
    if not pdfs or pdfs[0].stat().st_size == 0:
        raise RuntimeError(f"soffice produced empty/missing PDF for {doc_path}")
    return pdfs[0]


def verify_one(
    task: Tuple[str, str, str, str, Optional[str], str, str],
) -> Dict[str, object]:
    rel_doc, root_str, cli_str, soffice, pdfinfo, font_dir_str, tmp_root_str = task
    root = pathlib.Path(root_str)
    doc_path = (root / rel_doc).resolve()
    slug = rel_doc.replace("/", "__").replace(".", "_")
    work = pathlib.Path(tmp_root_str) / slug
    work.mkdir(parents=True, exist_ok=True)

    env = os.environ.copy()
    if pathlib.Path(font_dir_str).is_dir():
        env["DOCX4_FONT_DIR"] = font_dir_str

    saved_path = work / "roundtripped.docx"
    conv = subprocess.run(
        [cli_str, "convert", str(doc_path), str(saved_path)],
        env=env,
        capture_output=True,
        text=True,
    )
    if conv.returncode != 0 or not saved_path.is_file():
        return {
            "document": rel_doc,
            "ok": False,
            "error": f"docx4 convert failed: {conv.stderr.strip()}",
        }

    xml_errors: List[str] = []
    if rel_doc.lower().endswith(".docx"):
        xml_errors = canonical_xml_diff_docx(doc_path, saved_path)

    try:
        orig_pdf = soffice_to_pdf(soffice, doc_path, work / "pdf_orig", work / "prof_orig")
        saved_pdf = soffice_to_pdf(soffice, saved_path, work / "pdf_saved", work / "prof_saved")
        pages_orig = count_pdf_pages(orig_pdf, pdfinfo)
        pages_saved = count_pdf_pages(saved_pdf, pdfinfo)
    except Exception as exc:
        return {
            "document": rel_doc,
            "ok": False,
            "error": f"external reopen failed: {exc}",
        }

    ok = (not xml_errors) and (pages_orig == pages_saved)
    err_parts = list(xml_errors)
    if pages_orig != pages_saved:
        err_parts.append(f"reopen page count drift: orig={pages_orig} vs saved={pages_saved}")
    return {
        "document": rel_doc,
        "ok": ok,
        "pages_orig": pages_orig,
        "pages_saved": pages_saved,
        "xml_diff_errors": len(xml_errors),
        "error": "; ".join(err_parts),
    }


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Verify corpus roundtrip canonical XML diff and external headless reopen parity."
    )
    parser.add_argument("--cli", default="target/release/docx4", help="Path to docx4 CLI binary")
    parser.add_argument("--workers", type=int, default=min(os.cpu_count() or 2, 4), help="Parallel workers")
    parser.add_argument("--docs", nargs="*", help="Optional custom document list")
    args = parser.parse_args()

    root = pathlib.Path(__file__).resolve().parent.parent
    cli_path = (root / args.cli).resolve() if not pathlib.Path(args.cli).is_absolute() else pathlib.Path(args.cli)
    if not cli_path.is_file():
        sys.exit(f"ERROR: docx4 CLI not found at {cli_path}")
    soffice = find_executable(["soffice"])
    if not soffice:
        sys.exit("ERROR: `soffice` not found in PATH")
    pdfinfo = find_executable(["pdfinfo"])
    font_dir = root / "assets" / "fonts"
    docs = list(args.docs) if args.docs else list(DEFAULT_RT_DOCS)

    with tempfile.TemporaryDirectory(prefix="docx4_rt_reopen_") as tmp_root:
        tasks = [
            (d, str(root), str(cli_path), soffice, pdfinfo, str(font_dir), tmp_root)
            for d in docs
        ]
        workers = max(1, min(args.workers, len(tasks)))
        if workers == 1:
            results = [verify_one(t) for t in tasks]
        else:
            with concurrent.futures.ProcessPoolExecutor(max_workers=workers) as ex:
                results = list(ex.map(verify_one, tasks))

    failed = [r for r in results if not r["ok"]]
    print("| Document | Orig Pages | Saved Pages | XML Diff Errors | Status |")
    print("| :--- | :---: | :---: | ---: | :---: |")
    for r in results:
        st = "PASS" if r["ok"] else f"FAIL ({r.get('error', '')})"
        print(
            f"| `{r['document']}` | {r.get('pages_orig', '-')} | {r.get('pages_saved', '-')} | {r.get('xml_diff_errors', '-')} | {st} |"
        )
    if failed:
        for f in failed:
            print(f"FAIL: {f['document']}: {f['error']}", file=sys.stderr)
        return 1
    print(f"CORPUS_ROUNDTRIP_REOPEN=PASS docs={len(results)} page_matches={len(results)}/{len(results)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
