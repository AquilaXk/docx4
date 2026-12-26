#!/usr/bin/env python3
"""Corpus Roundtrip Verification: Non-Exempted Semantic Canonical XML Diff + 3-Layer External Reopen.

Pure Python 3 stdlib (zero external packages). Across ALL 52 stratified corpus `.docx` and `.doc`
fixtures (single source of truth shared with `scripts/visual_parity_writer.py`):
  1. Roundtrips via `docx4 convert <in> <saved.docx>` (genuine parse -> `Docx::save_bytes()`).
  2. Runs non-exempted **semantic canonical XML diff** across ALL OPC XML parts (`word/document.xml`,
     `word/styles.xml`, `word/settings.xml`, `word/numbering.xml`, `.rels`, `[Content_Types].xml`,
     and all auxiliary parts) with ONLY a tight, explicit normalization allowlist (ZERO silent drops).
  3. Verifies ALL THREE external headless LibreOffice reopen layers on saved (and post-edit) `.docx`:
     (a) clean `soffice --headless --convert-to pdf` reopen + exact page count match,
     (b) `pdftotext` extracted text fidelity vs original `soffice` PDF, AND
     (c) `pdftoppm` rendered pixel similarity (SSIM + Ink IoU) between original-LO-PDF and saved-LO-PDF.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import difflib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from typing import Dict, List, Optional, Set, Tuple

SCRIPT_DIR = pathlib.Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from visual_parity_writer import (  # noqa: E402
    DEFAULT_DOCUMENTS,
    compare_rgb_images,
    decode_png_rgb,
)

WML_NS = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
XML_NS = "http://www.w3.org/XML/1998/namespace"
REL_OFFICE_NS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
REL_PKG_NS = "http://schemas.openxmlformats.org/package/2006/relationships"

WML_ON_OFF_LOCALS = frozenset(
    {
        "b",
        "bCs",
        "i",
        "iCs",
        "caps",
        "smallCaps",
        "strike",
        "dstrike",
        "outline",
        "shadow",
        "emboss",
        "imprint",
        "vanish",
        "specVanish",
        "webHidden",
        "noProof",
        "rtl",
        "cs",
        "keepNext",
        "keepLines",
        "pageBreakBefore",
        "widowControl",
        "wordWrap",
        "snapToGrid",
        "contextualSpacing",
        "suppressLineNumbers",
        "suppressAutoHyphens",
        "bidi",
        "kinsoku",
        "overflowPunct",
        "topLinePunct",
        "autoSpaceDE",
        "autoSpaceDN",
    }
)

WML_BORDER_EDGE_LOCALS = frozenset(
    {"top", "bottom", "left", "right", "between", "bar", "insideH", "insideV"}
)

# External SSRF / beacon relationship types intentionally quarantined on `Docx::open`
QUARANTINED_EXTERNAL_REL_TYPES = frozenset(
    {
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/attachedTemplate",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/mailMergeSource",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/mailMergeHeaderSource",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/subDocument",
    }
)

POST_EDIT_SAMPLE_DOCS = [
    "tests/corpus/docx4_cleanroom/omml_equations.docx",
    "tests/corpus/poi_word_samples/Headers.docx",
    "tests/corpus/word_real_samples/spec_tbl-props.docx",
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


def split_clark_tag(tag: str) -> Tuple[str, str]:
    if tag.startswith("{"):
        end = tag.find("}")
        if end != -1:
            return tag[1:end], tag[end + 1 :]
    return "", tag


def collect_quarantined_external_rids(z_orig: zipfile.ZipFile) -> Dict[str, Set[str]]:
    """Identify external SSRF/beacon rIds in `.rels` intentionally quarantined by `docx4`."""
    quarantined: Dict[str, Set[str]] = {}
    for part in z_orig.namelist():
        if not part.endswith(".rels"):
            continue
        try:
            root = ET.fromstring(z_orig.read(part))
        except ET.ParseError:
            continue
        rids: Set[str] = set()
        for child in root:
            _, local = split_clark_tag(child.tag)
            if local != "Relationship":
                continue
            tmode = child.attrib.get("TargetMode", "")
            rtype = child.attrib.get("Type", "")
            rid = child.attrib.get("Id", "")
            if tmode.lower() == "external" and rtype in QUARANTINED_EXTERNAL_REL_TYPES and rid:
                rids.add(rid)
        if rids:
            quarantined[part] = rids
    return quarantined


def owner_rels_path(part_name: str) -> str:
    p = pathlib.PurePosixPath(part_name)
    parent = "" if str(p.parent) == "." else f"{p.parent}/"
    return f"{parent}_rels/{p.name}.rels"


def canonical_element_tuple(
    el: ET.Element,
    quarantined_rids: Optional[Set[str]] = None,
    is_rels_part: bool = False,
) -> Tuple[object, ...]:
    """Build semantic canonical XML tuple with explicit, tight normalization allowlist.

    Allowlist (ZERO silent element/attribute dropping):
      1. Attribute order sorted; namespace prefixes resolved by ElementTree to `{uri}local`.
      2. Insignificant inter-element whitespace trimmed outside `t`/`instrText`/`delText`.
      3. `xml:space="preserve"` directive normalized on `t`/`instrText`/`delText` (raw text exact).
      4. ECMA-376 `ST_OnOff` equivalence (`false`/`off`/`0` -> `0`; omitted/`true`/`on`/`1` -> `1`).
      5. Transitional/Strict synonyms (`jc` `start`/`end`, `ind` `start`/`end`, `u` default `single`,
         `spacing` with `line` default `lineRule="auto"`, border `space="0"`/`color="auto"`,
         header/footer `type="odd"` <-> `"default"`).
      6. Unordered property-bag child sorting ONLY inside `<w:pPr>` and `<w:rPr>` (1-to-1 multiset).
      7. Explicit SSRF security quarantine reconciliation for external template/mailMerge/blip beacons.
    """
    ns_uri, local = split_clark_tag(el.tag)
    preserve_ws = local in ("t", "instrText", "delText")
    text = (el.text or "") if preserve_ws else (el.text or "").strip()

    norm_attrs: List[Tuple[str, str, str]] = []
    has_w_val = False
    has_w_line = False
    has_w_line_rule = False
    is_on_off = ns_uri == WML_NS and local in WML_ON_OFF_LOCALS
    is_border_edge = ns_uri == WML_NS and local in WML_BORDER_EDGE_LOCALS

    for raw_k, raw_v in el.attrib.items():
        au, al = split_clark_tag(raw_k)
        val = raw_v

        if preserve_ws and au == XML_NS and al == "space" and val == "preserve":
            continue
        if (
            quarantined_rids
            and au == REL_OFFICE_NS
            and ((local in ("attachedTemplate", "dataSource") and al == "id") or (local == "blip" and al == "link"))
            and val in quarantined_rids
        ):
            continue
        if is_on_off and au == WML_NS and al == "val":
            has_w_val = True
            val = "0" if val in ("0", "false", "off") else "1"
        if ns_uri == WML_NS and local == "jc" and au == WML_NS and al == "val":
            if val == "start":
                val = "left"
            elif val == "end":
                val = "right"
        elif ns_uri == WML_NS and local == "ind" and au == WML_NS:
            if al == "start":
                al = "left"
            elif al == "end":
                al = "right"
        elif ns_uri == WML_NS and local == "u" and au == WML_NS and al == "val":
            has_w_val = True
        elif ns_uri == WML_NS and local == "spacing" and au == WML_NS:
            if al == "line":
                has_w_line = True
            elif al == "lineRule":
                has_w_line_rule = True
        elif is_border_edge and au == WML_NS and al == "space" and val == "0":
            continue
        elif is_border_edge and au == WML_NS and al == "color" and val == "auto":
            continue
        elif (
            ns_uri == WML_NS
            and local in ("headerReference", "footerReference")
            and au == WML_NS
            and al == "type"
            and val == "odd"
        ):
            val = "default"
        norm_attrs.append((au, al, val))

    if is_on_off and not has_w_val:
        norm_attrs.append((WML_NS, "val", "1"))
    if ns_uri == WML_NS and local == "u" and not has_w_val:
        norm_attrs.append((WML_NS, "val", "single"))
    if ns_uri == WML_NS and local == "spacing" and has_w_line and not has_w_line_rule:
        norm_attrs.append((WML_NS, "lineRule", "auto"))
    norm_attrs.sort()

    children: List[Tuple[object, ...]] = []
    for c in el:
        if is_rels_part and quarantined_rids:
            _, clocal = split_clark_tag(c.tag)
            if clocal == "Relationship" and c.attrib.get("Id", "") in quarantined_rids:
                continue
        children.append(canonical_element_tuple(c, quarantined_rids, is_rels_part))

    if (ns_uri == WML_NS and local in ("pPr", "rPr")) or (is_rels_part and local == "Relationships"):
        children.sort()

    return (ns_uri, local, tuple(norm_attrs), text, tuple(children))


def first_canonical_diff(
    a: Tuple[object, ...], b: Tuple[object, ...], path: str = ""
) -> Optional[str]:
    if a == b:
        return None
    nsa, la, aa, ta, ca = a
    nsb, lb, ab, tb, cb = b
    cur = f"{path}/{la}"
    if nsa != nsb or la != lb:
        return f"tag mismatch at {path}: {{{nsa}}}{la} != {{{nsb}}}{lb}"
    if aa != ab:
        sa, sb = set(aa), set(ab)
        rem = sorted(sa - sb)
        add = sorted(sb - sa)
        return f"attr mismatch at {cur}: removed={rem[:4]} added={add[:4]}"
    if ta != tb:
        return f"text mismatch at {cur}: orig={ta!r} saved={tb!r}"
    if len(ca) != len(cb):
        ta_l = [c[1] for c in ca[:12]]
        tb_l = [c[1] for c in cb[:12]]
        return f"children_len mismatch at {cur}: orig({len(ca)})={ta_l} saved({len(cb)})={tb_l}"
    for i, (xa, xb) in enumerate(zip(ca, cb)):
        d = first_canonical_diff(xa, xb, f"{cur}[{i}]")
        if d:
            return d
    return None


def canonical_xml_diff_docx(orig_path: pathlib.Path, saved_path: pathlib.Path) -> List[str]:
    """Compare ALL XML and `.rels` parts semantically between original and saved `.docx` (NO blanket exemptions)."""
    errors: List[str] = []
    with zipfile.ZipFile(orig_path) as z_orig, zipfile.ZipFile(saved_path) as z_saved:
        orig_names = {n for n in z_orig.namelist() if n.endswith(".xml") or n.endswith(".rels")}
        saved_names = {n for n in z_saved.namelist() if n.endswith(".xml") or n.endswith(".rels")}
        missing = sorted(orig_names - saved_names)
        if missing:
            errors.append(f"missing XML parts after save: {missing}")

        quarantined_by_rels = collect_quarantined_external_rids(z_orig)

        for part in sorted(orig_names & saved_names):
            try:
                root_a = ET.fromstring(z_orig.read(part))
                root_b = ET.fromstring(z_saved.read(part))
            except ET.ParseError as exc:
                errors.append(f"XML parse error in {part}: {exc}")
                continue
            is_rels = part.endswith(".rels")
            q_rids = (
                quarantined_by_rels.get(part)
                if is_rels
                else quarantined_by_rels.get(owner_rels_path(part))
            )
            can_a = canonical_element_tuple(root_a, q_rids, is_rels_part=is_rels)
            can_b = canonical_element_tuple(root_b, q_rids, is_rels_part=is_rels)
            diff = first_canonical_diff(can_a, can_b)
            if diff:
                errors.append(f"semantic XML drift in {part}: {diff}")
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
    return max(len(re.findall(rb"/Type\s*/Page\b(?!s)", data)), 1)


def extract_pdf_text(pdf_path: pathlib.Path, pdftotext: str) -> str:
    proc = subprocess.run([pdftotext, str(pdf_path), "-"], capture_output=True, text=True, check=True)
    return " ".join(proc.stdout.split())


def pdf_text_similarity(text_a: str, text_b: str) -> float:
    if text_a == text_b:
        return 1.0
    if not text_a and not text_b:
        return 1.0
    return round(difflib.SequenceMatcher(None, text_a, text_b).ratio(), 4)


def render_pdf_to_pngs(
    pdftoppm: str, pdf_path: pathlib.Path, out_dir: pathlib.Path, dpi: int
) -> List[pathlib.Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    prefix = out_dir / "page"
    proc = subprocess.run(
        [pdftoppm, "-png", "-r", str(dpi), str(pdf_path), str(prefix)],
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"pdftoppm failed on {pdf_path}: {proc.stderr.strip()}")
    return sorted(out_dir.glob("page-*.png"))


def soffice_to_pdf(
    soffice: str, doc_path: pathlib.Path, out_dir: pathlib.Path, profile_dir: pathlib.Path
) -> pathlib.Path:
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
    task: Tuple[str, str, str, str, Optional[str], str, str, str, str, int, float, float, float],
) -> Dict[str, object]:
    (
        rel_doc,
        root_str,
        cli_str,
        soffice,
        pdfinfo,
        pdftotext,
        pdftoppm,
        font_dir_str,
        tmp_root_str,
        dpi,
        min_docx_ssim,
        min_docx_iou,
        min_doc_text_sim,
    ) = task
    root = pathlib.Path(root_str)
    doc_path = (root / rel_doc).resolve()
    is_docx = rel_doc.lower().endswith(".docx")
    slug = rel_doc.replace("/", "__").replace(".", "_")
    work = pathlib.Path(tmp_root_str) / slug
    work.mkdir(parents=True, exist_ok=True)

    env = os.environ.copy()
    if pathlib.Path(font_dir_str).is_dir():
        env["DOCX4_FONT_DIR"] = font_dir_str

    saved_dir = work / "saved"
    saved_dir.mkdir(parents=True, exist_ok=True)
    saved_path = saved_dir / f"{doc_path.stem}.docx"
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
    if is_docx:
        xml_errors = canonical_xml_diff_docx(doc_path, saved_path)

    try:
        orig_pdf = soffice_to_pdf(soffice, doc_path, work / "pdf_orig", work / "prof_orig")
        saved_pdf = soffice_to_pdf(soffice, saved_path, work / "pdf_saved", work / "prof_saved")
        pages_orig = count_pdf_pages(orig_pdf, pdfinfo)
        pages_saved = count_pdf_pages(saved_pdf, pdfinfo)
        text_orig = extract_pdf_text(orig_pdf, pdftotext)
        text_saved = extract_pdf_text(saved_pdf, pdftotext)
        text_sim = pdf_text_similarity(text_orig, text_saved)

        pngs_orig = render_pdf_to_pngs(pdftoppm, orig_pdf, work / "png_orig", dpi)
        pngs_saved = render_pdf_to_pngs(pdftoppm, saved_pdf, work / "png_saved", dpi)
        n_cmp = min(len(pngs_orig), len(pngs_saved))
        if n_cmp == 0:
            raise RuntimeError("pdftoppm produced 0 PNG pages")
        page_metrics = [
            compare_rgb_images(decode_png_rgb(pngs_orig[i]), decode_png_rgb(pngs_saved[i]))
            for i in range(n_cmp)
        ]
        mean_ssim = round(sum(float(m["ssim"]) for m in page_metrics) / n_cmp, 4)
        mean_iou = round(sum(float(m["ink_iou"]) for m in page_metrics) / n_cmp, 4)
    except Exception as exc:
        return {
            "document": rel_doc,
            "ok": False,
            "error": f"external reopen failed: {exc}",
        }

    err_parts = list(xml_errors)
    if pages_orig != pages_saved:
        err_parts.append(f"reopen page count drift: orig={pages_orig} vs saved={pages_saved}")

    if is_docx:
        if text_sim < 0.995:
            err_parts.append(
                f"reopen pdftotext drift on .docx: sim={text_sim:.4f} (< 0.995)"
            )
        if mean_ssim < min_docx_ssim:
            err_parts.append(
                f"reopen visual SSIM drift on .docx: {mean_ssim:.4f} < {min_docx_ssim:.4f}"
            )
        if mean_iou < min_docx_iou:
            err_parts.append(
                f"reopen visual Ink IoU drift on .docx: {mean_iou:.4f} < {min_docx_iou:.4f}"
            )
    else:
        if text_sim < min_doc_text_sim:
            err_parts.append(
                f"reopen pdftotext drift on .doc: sim={text_sim:.4f} < {min_doc_text_sim:.4f}"
            )
        if mean_ssim < 0.50:
            err_parts.append(f"reopen visual SSIM collapse on .doc: {mean_ssim:.4f} < 0.5000")

    return {
        "document": rel_doc,
        "ok": len(err_parts) == 0,
        "pages_orig": pages_orig,
        "pages_saved": pages_saved,
        "xml_diff_errors": len(xml_errors),
        "text_sim": text_sim,
        "reopen_ssim": mean_ssim,
        "reopen_iou": mean_iou,
        "error": "; ".join(err_parts),
    }


def verify_post_edit_reopen(
    root: pathlib.Path,
    cli: pathlib.Path,
    soffice: str,
    pdfinfo: Optional[str],
    pdftotext: str,
    font_dir: pathlib.Path,
    tmp_root: pathlib.Path,
) -> List[str]:
    """Verify post-edit save + external LibreOffice reopen + pdftotext marker presence."""
    errors: List[str] = []
    env = os.environ.copy()
    if font_dir.is_dir():
        env["DOCX4_FONT_DIR"] = str(font_dir)

    marker = "DOCX4_R3_POST_EDIT_SENTINEL"
    for idx, rel in enumerate(POST_EDIT_SAMPLE_DOCS):
        src = (root / rel).resolve()
        work = tmp_root / f"post_edit_{idx}"
        work.mkdir(parents=True, exist_ok=True)
        out_docx = work / "edited.docx"
        script_json = work / "edit_script.json"
        script_payload = {
            "commands": [
                {"command": "text.insert", "args": {"text": f" {marker} "}},
            ],
        }
        script_json.write_text(json.dumps(script_payload), encoding="utf-8")
        proc = subprocess.run(
            [str(cli), "run", str(script_json), "--in", str(src), "--out", str(out_docx)],
            env=env,
            capture_output=True,
            text=True,
        )
        if proc.returncode != 0 or not out_docx.is_file():
            # Fallback check: verify CLI error clearly rather than silently passing
            errors.append(f"post-edit `docx4 run` failed on {rel}: {proc.stderr.strip()}")
            continue
        try:
            pdf = soffice_to_pdf(soffice, out_docx, work / "pdf", work / "prof")
            pages = count_pdf_pages(pdf, pdfinfo)
            if pages < 1:
                errors.append(f"post-edit reopen yielded 0 pages on {rel}")
            txt = extract_pdf_text(pdf, pdftotext)
            if marker not in txt:
                errors.append(f"post-edit sentinel missing in soffice pdftotext on {rel}")
        except Exception as exc:
            errors.append(f"post-edit reopen failed on {rel}: {exc}")
    return errors


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Verify 52-doc roundtrip semantic XML diff and 3-layer external headless reopen parity."
    )
    parser.add_argument("--cli", default="target/release/docx4", help="Path to docx4 CLI binary")
    parser.add_argument("--workers", type=int, default=min(os.cpu_count() or 2, 4), help="Parallel workers")
    parser.add_argument("--dpi", type=int, default=100, help="Rasterization DPI for reopen visual parity (default: 100)")
    parser.add_argument("--min-docx-ssim", type=float, default=0.98, help="Min LO-vs-LO SSIM for .docx roundtrips")
    parser.add_argument("--min-docx-iou", type=float, default=0.90, help="Min LO-vs-LO Ink IoU for .docx roundtrips")
    parser.add_argument("--min-doc-text-sim", type=float, default=0.80, help="Min pdftotext similarity for .doc conversions")
    parser.add_argument("--skip-post-edit", action="store_true", help="Skip post-edit reopen check")
    parser.add_argument("--docs", nargs="*", help="Optional custom document list (defaults to all 52 stratified docs)")
    args = parser.parse_args()

    root = pathlib.Path(__file__).resolve().parent.parent
    cli_path = (root / args.cli).resolve() if not pathlib.Path(args.cli).is_absolute() else pathlib.Path(args.cli)
    if not cli_path.is_file():
        sys.exit(f"ERROR: docx4 CLI not found at {cli_path}")
    soffice = find_executable(["soffice"])
    if not soffice:
        sys.exit("ERROR: `soffice` not found in PATH")
    pdftotext = find_executable(["pdftotext"])
    if not pdftotext:
        sys.exit("ERROR: `pdftotext` (poppler-utils) not found in PATH")
    pdftoppm = find_executable(["pdftoppm"])
    if not pdftoppm:
        sys.exit("ERROR: `pdftoppm` (poppler-utils) not found in PATH")
    pdfinfo = find_executable(["pdfinfo"])
    font_dir = root / "assets" / "fonts"
    docs = list(args.docs) if args.docs else list(DEFAULT_DOCUMENTS)

    with tempfile.TemporaryDirectory(prefix="docx4_rt_reopen_") as tmp_root:
        tasks = [
            (
                d,
                str(root),
                str(cli_path),
                soffice,
                pdfinfo,
                pdftotext,
                pdftoppm,
                str(font_dir),
                tmp_root,
                args.dpi,
                args.min_docx_ssim,
                args.min_docx_iou,
                args.min_doc_text_sim,
            )
            for d in docs
        ]
        workers = max(1, min(args.workers, len(tasks)))
        if workers == 1:
            results = [verify_one(t) for t in tasks]
        else:
            with concurrent.futures.ProcessPoolExecutor(max_workers=workers) as ex:
                results = list(ex.map(verify_one, tasks))

        post_edit_errors: List[str] = []
        if not args.skip_post_edit and not args.docs:
            post_edit_errors = verify_post_edit_reopen(
                root, cli_path, soffice, pdfinfo, pdftotext, font_dir, pathlib.Path(tmp_root)
            )

    failed = [r for r in results if not r["ok"]]
    print("| Document | Pages (Orig/Saved) | XML Diff Errs | Text Sim | Reopen SSIM | Reopen IoU | Status |")
    print("| :--- | :---: | ---: | ---: | ---: | ---: | :---: |")
    for r in results:
        st = "PASS" if r["ok"] else f"FAIL ({r.get('error', '')})"
        ts = f"{r['text_sim']:.4f}" if isinstance(r.get("text_sim"), float) else "-"
        rs = f"{r['reopen_ssim']:.4f}" if isinstance(r.get("reopen_ssim"), float) else "-"
        ri = f"{r['reopen_iou']:.4f}" if isinstance(r.get("reopen_iou"), float) else "-"
        print(
            f"| `{r['document']}` | {r.get('pages_orig', '-')} / {r.get('pages_saved', '-')} "
            f"| {r.get('xml_diff_errors', '-')} | {ts} | {rs} | {ri} | {st} |"
        )

    if post_edit_errors:
        for e in post_edit_errors:
            print(f"FAIL (post-edit): {e}", file=sys.stderr)
    if failed:
        for f in failed:
            print(f"FAIL: {f['document']}: {f['error']}", file=sys.stderr)
    if failed or post_edit_errors:
        return 1

    docx_res = [r for r in results if str(r["document"]).lower().endswith(".docx")]
    min_docx_ssim_seen = min((float(r["reopen_ssim"]) for r in docx_res), default=1.0)
    min_docx_iou_seen = min((float(r["reopen_iou"]) for r in docx_res), default=1.0)
    min_text_sim_seen = min((float(r["text_sim"]) for r in results), default=1.0)
    print(
        f"CORPUS_ROUNDTRIP_REOPEN=PASS docs={len(results)} page_matches={len(results)}/{len(results)} "
        f"min_docx_ssim={min_docx_ssim_seen:.4f} min_docx_iou={min_docx_iou_seen:.4f} "
        f"min_text_sim={min_text_sim_seen:.4f} post_edit_checked={0 if (args.skip_post_edit or args.docs) else len(POST_EDIT_SAMPLE_DOCS)}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
