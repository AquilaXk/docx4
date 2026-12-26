#!/usr/bin/env python3
"""External Visual Parity Harness: docx4 (PNG & PDF) vs Headless Reference Renderer.

Zero external Python packages (pure Python 3 stdlib).
Auto-discovers `soffice` and `pdftoppm`, renders showcase and permissive
upstream corpus `.docx`/`.doc` documents at 150 DPI, and reports whole-page AND
foreground-only (ink-union) exact 0-LSB, within-16-LSB, MAE, SSIM, page-count
parity, and docx4-PNG vs docx4-PDF consistency.
"""

import argparse
import concurrent.futures
import json
import math
import os
import pathlib
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib
from typing import Dict, List, Optional, Tuple


DEFAULT_DOCUMENTS = [
    # Original 25 real corpus documents (100% retained for apples-to-apples continuity)
    "tests/corpus/poi_word_samples/61745.docx",
    "tests/corpus/poi_word_samples/chartex.docx",
    "tests/corpus/poi_word_samples/DiffFirstPageHeadFoot.docx",
    "tests/corpus/word_real_samples/spec_shp-inline-shape-access.docx",
    "tests/corpus/word_real_samples/unit_having-images.docx",
    "tests/corpus/word_real_samples/spec_tbl-props.docx",
    "tests/corpus/docx_rs_samples/fixtures__insert_table__insert_table.docx",
    "tests/corpus/poi_word_samples/FancyFoot.docx",
    "tests/corpus/poi_word_samples/Headers.docx",
    "tests/corpus/poi_word_samples/ComplexNumberedLists.docx",
    "tests/corpus/docx_rs_samples/fixtures__table_border__table_border.docx",
    "tests/corpus/docx_rs_samples/fixtures__nested_table__nested_table.docx",
    "tests/corpus/poi_word_samples/heading123.docx",
    "tests/corpus/poi_word_samples/footnotes.docx",
    "tests/corpus/poi_word_samples/testComment.docx",
    "tests/corpus/poi_word_samples/FldSimple.docx",
    "tests/corpus/poi_word_samples/TestTableCellAlign.docx",
    "tests/corpus/poi_word_samples/WithTabs.docx",
    "tests/corpus/word_real_samples/spec_par-hyperlinks.docx",
    "tests/corpus/word_real_samples/spec_txt-font-props.docx",
    "tests/corpus/apache_poi_doc/Lists.doc",
    "tests/corpus/apache_poi_doc/47304.doc",
    "tests/corpus/apache_poi_doc/52420.doc",
    "tests/corpus/apache_poi_doc/56880.doc",
    "tests/corpus/apache_poi_doc/Bug44603.doc",
    # Round 2 stratified expansion (+27 docs -> 52 real corpus docs):
    # OMML equations, styles, colors, highlights, tabs, alignment, line spacing, CJK/RTL
    "tests/corpus/docx4_cleanroom/omml_equations.docx",
    "tests/corpus/word_real_samples/spec_par-alignment.docx",
    "tests/corpus/word_real_samples/spec_fnt-color.docx",
    "tests/corpus/word_real_samples/spec_txt-font-highlight-color.docx",
    "tests/corpus/word_real_samples/spec_run-char-style.docx",
    "tests/corpus/word_real_samples/spec_run-enumerated-props.docx",
    "tests/corpus/word_real_samples/spec_sty-known-styles.docx",
    "tests/corpus/word_real_samples/spec_tab-stops.docx",
    # Tables, cell props, column props, vertical alignment, gridAfter, table alignment
    "tests/corpus/word_real_samples/spec_tbl-2x2-table.docx",
    "tests/corpus/word_real_samples/spec_tbl-cell-props.docx",
    "tests/corpus/word_real_samples/spec_tbl-col-props.docx",
    "tests/corpus/word_real_samples/spec_tbl-cell-access.docx",
    "tests/corpus/docx_rs_samples/fixtures__table_valign__table_valign.docx",
    "tests/corpus/docx_rs_samples/fixtures__grid_after__grid_after.docx",
    "tests/corpus/poi_word_samples/table-alignment.docx",
    # Numbering, headers/footers, odd/even, first-page, notes, tracked changes, CJK spacing
    "tests/corpus/word_real_samples/spec_num-having-numbering-part.docx",
    "tests/corpus/word_real_samples/spec_hdr-header-footer.docx",
    "tests/corpus/word_real_samples/spec_sct-first-page-hdrftr.docx",
    "tests/corpus/word_real_samples/spec_doc-odd-even-hdrs.docx",
    "tests/corpus/docx_rs_samples/fixtures__dstrike__dstrike.docx",
    "tests/corpus/docx_rs_samples/fixtures__highlight_and_underline__highlight_and_underline.docx",
    "tests/corpus/docx_rs_samples/fixtures__header_footer__header_footer.docx",
    "tests/corpus/docx_rs_samples/fixtures__footer__footer.docx",
    "tests/corpus/docx_rs_samples/fixtures__footnotes__footnotes.docx",
    # Binary .doc tables, lists, multi-column
    "tests/corpus/apache_poi_doc/simple-table.doc",
    "tests/corpus/apache_poi_doc/simple-list.doc",
    "tests/corpus/apache_poi_doc/57603-seven_columns.doc",
]

SELF_ARTIFACT_DOCUMENTS = [
    "artifacts/docx4_phase5_reference.docx",
    "artifacts/docx4_phase2_showcase.docx",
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


def find_docx4_cli(root: pathlib.Path, explicit: Optional[str]) -> pathlib.Path:
    if explicit:
        return pathlib.Path(explicit)
    for rel in ("target/release/docx4", "target/debug/docx4"):
        cand = root / rel
        if cand.is_file():
            return cand
    raise FileNotFoundError(
        "docx4 CLI binary not found; build with `cargo build -p docx4-cli --bin docx4` or pass --cli"
    )


def paeth_predictor(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa = abs(p - a)
    pb = abs(p - b)
    pc = abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def decode_png_rgb(path: pathlib.Path) -> Tuple[int, int, bytearray]:
    """Pure-Python PNG decoder returning (width, height, tightly packed RGB bytes)."""
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"not a PNG file: {path}")

    pos = 8
    width = height = bit_depth = color_type = interlace = 0
    idat_chunks: List[bytes] = []
    palette: bytes = b""

    while pos + 8 <= len(data):
        length, ctype = struct.unpack(">I4s", data[pos : pos + 8])
        pos += 8
        chunk = data[pos : pos + length]
        pos += length + 4
        if ctype == b"IHDR":
            width, height, bit_depth, color_type, _comp, _filt, interlace = struct.unpack(
                ">IIBBBBB", chunk
            )
        elif ctype == b"PLTE":
            palette = chunk
        elif ctype == b"IDAT":
            idat_chunks.append(chunk)
        elif ctype == b"IEND":
            break

    if interlace != 0:
        raise ValueError(f"interlaced PNG unsupported: {path}")
    if bit_depth != 8:
        raise ValueError(f"unsupported bit depth {bit_depth} in {path}")

    if color_type == 2:
        bpp = 3
    elif color_type == 6:
        bpp = 4
    elif color_type == 0:
        bpp = 1
    elif color_type == 4:
        bpp = 2
    elif color_type == 3:
        bpp = 1
    else:
        raise ValueError(f"unsupported PNG color type {color_type} in {path}")

    raw = zlib.decompress(b"".join(idat_chunks))
    stride = width * bpp
    recon = bytearray(height * stride)
    src = 0

    for y in range(height):
        filt = raw[src]
        src += 1
        row_off = y * stride
        prev_off = (y - 1) * stride
        if filt == 0:
            recon[row_off : row_off + stride] = raw[src : src + stride]
        elif filt == 1:
            for i in range(stride):
                a = recon[row_off + i - bpp] if i >= bpp else 0
                recon[row_off + i] = (raw[src + i] + a) & 0xFF
        elif filt == 2:
            for i in range(stride):
                b = recon[prev_off + i] if y > 0 else 0
                recon[row_off + i] = (raw[src + i] + b) & 0xFF
        elif filt == 3:
            for i in range(stride):
                a = recon[row_off + i - bpp] if i >= bpp else 0
                b = recon[prev_off + i] if y > 0 else 0
                recon[row_off + i] = (raw[src + i] + ((a + b) >> 1)) & 0xFF
        elif filt == 4:
            for i in range(stride):
                a = recon[row_off + i - bpp] if i >= bpp else 0
                b = recon[prev_off + i] if y > 0 else 0
                c = recon[prev_off + i - bpp] if (y > 0 and i >= bpp) else 0
                recon[row_off + i] = (raw[src + i] + paeth_predictor(a, b, c)) & 0xFF
        else:
            raise ValueError(f"unknown PNG filter {filt} in {path}")
        src += stride

    if color_type == 2:
        return width, height, recon

    rgb = bytearray(width * height * 3)
    if color_type == 6:
        # Composite RGBA onto white canvas so alpha-blended pixels compare cleanly with RGB pdftoppm
        di = 0
        for si in range(0, len(recon), 4):
            r, g, b, a = recon[si], recon[si + 1], recon[si + 2], recon[si + 3]
            if a == 255:
                rgb[di] = r
                rgb[di + 1] = g
                rgb[di + 2] = b
            elif a == 0:
                rgb[di] = 255
                rgb[di + 1] = 255
                rgb[di + 2] = 255
            else:
                inv = 255 - a
                rgb[di] = (r * a + 255 * inv + 127) // 255
                rgb[di + 1] = (g * a + 255 * inv + 127) // 255
                rgb[di + 2] = (b * a + 255 * inv + 127) // 255
            di += 3
    elif color_type == 0:
        di = 0
        for v in recon:
            rgb[di] = v
            rgb[di + 1] = v
            rgb[di + 2] = v
            di += 3
    elif color_type == 4:
        di = 0
        for si in range(0, len(recon), 2):
            v, a = recon[si], recon[si + 1]
            c = (v * a + 255 * (255 - a) + 127) // 255
            rgb[di] = c
            rgb[di + 1] = c
            rgb[di + 2] = c
            di += 3
    elif color_type == 3:
        di = 0
        for idx in recon:
            po = idx * 3
            rgb[di] = palette[po]
            rgb[di + 1] = palette[po + 1]
            rgb[di + 2] = palette[po + 2]
            di += 3

    return width, height, rgb


def compare_rgb_images(
    a: Tuple[int, int, bytearray],
    b: Tuple[int, int, bytearray],
    ink_luma_threshold: float = 245.0,
) -> Dict[str, object]:
    """Compute whole-page AND foreground-only (ink-union) parity metrics."""
    wa, ha, bufa = a
    wb, hb, bufb = b
    w = min(wa, wb)
    h = min(ha, hb)
    total_px = w * h

    exact_match = 0
    within16_match = 0
    sum_abs_err = 0

    fg_union = 0
    fg_exact = 0
    fg_within16 = 0
    fg_within16_1px = 0
    fg_sum_abs_err = 0

    ink_a = 0
    ink_b = 0
    ink_both = 0
    fg_miss_coords: List[Tuple[int, int, bool, bool]] = []

    # Prepare 16x16 luminance block statistics for SSIM
    bx_count = w // 16
    by_count = h // 16
    luma_a = bytearray(total_px)
    luma_b = bytearray(total_px)

    for y in range(h):
        ra = y * wa * 3
        rb = y * wb * 3
        row_l = y * w
        for x in range(w):
            ia = ra + x * 3
            ib = rb + x * 3
            ar, ag, ab = bufa[ia], bufa[ia + 1], bufa[ia + 2]
            br, bg, bb = bufb[ib], bufb[ib + 1], bufb[ib + 2]

            dr = abs(ar - br)
            dg = abs(ag - bg)
            db = abs(ab - bb)
            max_d = dr if dr >= dg and dr >= db else (dg if dg >= db else db)
            err_sum = dr + dg + db
            sum_abs_err += err_sum

            if max_d == 0:
                exact_match += 1
                within16_match += 1
            elif max_d <= 16:
                within16_match += 1

            # BT.601 integer luma approximation
            la = (77 * ar + 150 * ag + 29 * ab) >> 8
            lb = (77 * br + 150 * bg + 29 * bb) >> 8
            luma_a[row_l + x] = la
            luma_b[row_l + x] = lb

            is_ia = la < ink_luma_threshold
            is_ib = lb < ink_luma_threshold
            if is_ia:
                ink_a += 1
            if is_ib:
                ink_b += 1
            if is_ia and is_ib:
                ink_both += 1
            if is_ia or is_ib:
                fg_union += 1
                fg_sum_abs_err += err_sum
                if max_d == 0:
                    fg_exact += 1
                    fg_within16 += 1
                    fg_within16_1px += 1
                elif max_d <= 16:
                    fg_within16 += 1
                    fg_within16_1px += 1
                else:
                    fg_miss_coords.append((x, y, is_ia, is_ib))

    # Bidirectional +/-1px 3x3 neighborhood within-16 LSB check on remaining foreground misses
    for x, y, is_ia, is_ib in fg_miss_coords:
        y0 = y - 1 if y > 0 else 0
        y1 = y + 1 if y + 1 < h else h - 1
        x0 = x - 1 if x > 0 else 0
        x1 = x + 1 if x + 1 < w else w - 1
        ok = True
        if is_ia:
            ia = (y * wa + x) * 3
            ar, ag, ab = bufa[ia], bufa[ia + 1], bufa[ia + 2]
            found_b = False
            for ny in range(y0, y1 + 1):
                rb = ny * wb * 3
                for nx in range(x0, x1 + 1):
                    ib = rb + nx * 3
                    if (
                        abs(ar - bufb[ib]) <= 16
                        and abs(ag - bufb[ib + 1]) <= 16
                        and abs(ab - bufb[ib + 2]) <= 16
                    ):
                        found_b = True
                        break
                if found_b:
                    break
            if not found_b:
                ok = False
        if ok and is_ib:
            ib = (y * wb + x) * 3
            br, bg, bb = bufb[ib], bufb[ib + 1], bufb[ib + 2]
            found_a = False
            for ny in range(y0, y1 + 1):
                ra = ny * wa * 3
                for nx in range(x0, x1 + 1):
                    ia = ra + nx * 3
                    if (
                        abs(br - bufa[ia]) <= 16
                        and abs(bg - bufa[ia + 1]) <= 16
                        and abs(bb - bufa[ia + 2]) <= 16
                    ):
                        found_a = True
                        break
                if found_a:
                    break
            if not found_a:
                ok = False
        if ok:
            fg_within16_1px += 1

    # 16x16 block luminance SSIM
    c1 = (0.01 * 255.0) ** 2
    c2 = (0.03 * 255.0) ** 2
    ssim_sum = 0.0
    blocks = 0
    fg_ssim_sum = 0.0
    fg_blocks = 0

    for by in range(by_count):
        y0 = by * 16
        for bx in range(bx_count):
            x0 = bx * 16
            sa = sb = sa2 = sb2 = sab = 0.0
            has_ink = False
            for dy in range(16):
                off = (y0 + dy) * w + x0
                for dx in range(16):
                    va = luma_a[off + dx]
                    vb = luma_b[off + dx]
                    if va < ink_luma_threshold or vb < ink_luma_threshold:
                        has_ink = True
                    sa += va
                    sb += vb
                    sa2 += va * va
                    sb2 += vb * vb
                    sab += va * vb
            n = 256.0
            ma = sa / n
            mb = sb / n
            va2 = max(0.0, sa2 / n - ma * ma)
            vb2 = max(0.0, sb2 / n - mb * mb)
            cov = sab / n - ma * mb
            num = (2.0 * ma * mb + c1) * (2.0 * cov + c2)
            den = (ma * ma + mb * mb + c1) * (va2 + vb2 + c2)
            s = num / den if den > 0.0 else 1.0
            ssim_sum += s
            blocks += 1
            if has_ink:
                fg_ssim_sum += s
                fg_blocks += 1

    whole_mae = sum_abs_err / (total_px * 3.0) if total_px else 0.0
    fg_mae = fg_sum_abs_err / (fg_union * 3.0) if fg_union else 0.0
    ink_iou = (ink_both / fg_union) if fg_union else 1.0

    return {
        "dims_a": [wa, ha],
        "dims_b": [wb, hb],
        "dim_match": (wa == wb and ha == hb),
        "compared_px": total_px,
        "exact_diff_px": total_px - exact_match,
        "exact_match_pct": round(100.0 * exact_match / max(total_px, 1), 3),
        "within16_pct": round(100.0 * within16_match / max(total_px, 1), 3),
        "mae": round(whole_mae, 4),
        "ssim": round(ssim_sum / max(blocks, 1), 4),
        "ink_a_px": ink_a,
        "ink_b_px": ink_b,
        "ink_a_pct": round(100.0 * ink_a / max(total_px, 1), 3),
        "ink_b_pct": round(100.0 * ink_b / max(total_px, 1), 3),
        "is_blank_a": (ink_a == 0),
        "is_blank_b": (ink_b == 0),
        "ink_iou": round(ink_iou, 4),
        "fg_union_px": fg_union,
        "fg_exact_pct": round(100.0 * fg_exact / max(fg_union, 1), 3) if fg_union else 100.0,
        "fg_within16_pct": round(100.0 * fg_within16 / max(fg_union, 1), 3) if fg_union else 100.0,
        "fg_within16_1px_pct": round(100.0 * fg_within16_1px / max(fg_union, 1), 3) if fg_union else 100.0,
        "fg_mae": round(fg_mae, 4),
        "fg_ssim": round(fg_ssim_sum / max(fg_blocks, 1), 4) if fg_blocks else 1.0,
    }


def run_checked(cmd: List[str], env: Optional[Dict[str, str]] = None, cwd: Optional[pathlib.Path] = None) -> None:
    res = subprocess.run(cmd, env=env, cwd=str(cwd) if cwd else None, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(
            f"command failed ({res.returncode}): {' '.join(cmd)}\nstdout:\n{res.stdout}\nstderr:\n{res.stderr}"
        )


def render_reference_pages(
    soffice: str,
    pdftoppm: str,
    doc_path: pathlib.Path,
    work_dir: pathlib.Path,
    dpi: int,
) -> List[pathlib.Path]:
    ref_dir = work_dir / "ref"
    ref_profile = work_dir / "ref_profile"
    ref_dir.mkdir(parents=True, exist_ok=True)
    ref_profile.mkdir(parents=True, exist_ok=True)

    run_checked(
        [
            soffice,
            "--headless",
            "--nologo",
            "--nodefault",
            "--norestore",
            f"-env:UserInstallation=file://{ref_profile}",
            "--convert-to",
            "pdf",
            "--outdir",
            str(ref_dir),
            str(doc_path),
        ]
    )
    pdfs = sorted(ref_dir.glob("*.pdf"))
    if not pdfs:
        raise RuntimeError(f"Headless reference renderer did not produce a PDF for {doc_path}")

    png_prefix = ref_dir / "page"
    run_checked([pdftoppm, "-png", "-r", str(dpi), str(pdfs[0]), str(png_prefix)])
    return sorted(ref_dir.glob("page-*.png"))


def render_docx4_pages(
    cli: pathlib.Path,
    pdftoppm: str,
    doc_path: pathlib.Path,
    work_dir: pathlib.Path,
    dpi: int,
    font_dir: pathlib.Path,
) -> Tuple[List[pathlib.Path], List[pathlib.Path]]:
    env = os.environ.copy()
    if font_dir.is_dir():
        env["DOCX4_FONT_DIR"] = str(font_dir)

    png_dir = work_dir / "docx4_png"
    pdf_dir = work_dir / "docx4_pdf"
    png_dir.mkdir(parents=True, exist_ok=True)
    pdf_dir.mkdir(parents=True, exist_ok=True)

    run_checked([str(cli), "render", str(doc_path), str(png_dir), "--dpi", str(dpi)], env=env)
    docx4_pngs = sorted(png_dir.glob("page_*.png"))

    pdf_out = pdf_dir / "out.pdf"
    run_checked([str(cli), "pdf", str(doc_path), str(pdf_out)], env=env)
    run_checked([pdftoppm, "-png", "-r", str(dpi), str(pdf_out), str(pdf_dir / "pdfpage")])
    docx4_pdf_pngs = sorted(pdf_dir.glob("pdfpage-*.png"))

    return docx4_pngs, docx4_pdf_pngs


def _evaluate_single_document(
    task: Tuple[str, str, str, str, str, str, int, str, bool, str],
) -> Dict[str, object]:
    (
        rel_doc,
        root_str,
        soffice,
        pdftoppm,
        cli_str,
        font_dir_str,
        dpi,
        out_dir_str,
        save_pngs,
        tmp_root_str,
    ) = task
    root = pathlib.Path(root_str)
    cli = pathlib.Path(cli_str)
    font_dir = pathlib.Path(font_dir_str)
    out_dir = pathlib.Path(out_dir_str)
    tmp_root = pathlib.Path(tmp_root_str)

    doc_path = (root / rel_doc).resolve()
    if not doc_path.is_file():
        raise FileNotFoundError(f"missing visual parity document: {rel_doc}")
    slug = rel_doc.replace("/", "__")
    if slug.endswith(".docx"):
        slug = slug[:-5]
    elif slug.endswith(".doc"):
        slug = slug[:-4]
    work = tmp_root / slug
    work.mkdir(parents=True, exist_ok=True)

    ref_pngs = render_reference_pages(soffice, pdftoppm, doc_path, work, dpi)
    d4_pngs, d4_pdf_pngs = render_docx4_pages(cli, pdftoppm, doc_path, work, dpi, font_dir)

    if save_pngs:
        rdir = out_dir / "renders" / slug
        rdir.mkdir(parents=True, exist_ok=True)
        for p in ref_pngs:
            shutil.copy2(p, rdir / f"ref_{p.name}")
        for p in d4_pngs:
            shutil.copy2(p, rdir / f"docx4_{p.name}")
        for p in d4_pdf_pngs:
            shutil.copy2(p, rdir / f"docx4pdf_{p.name}")

    page_match = len(d4_pngs) == len(ref_pngs)
    pages_vs_ref = []
    pages_pdf_vs_ref = []
    pages_png_vs_pdf = []

    for i in range(min(len(d4_pngs), len(ref_pngs))):
        img_d4 = decode_png_rgb(d4_pngs[i])
        img_ref = decode_png_rgb(ref_pngs[i])
        m_ref = compare_rgb_images(img_d4, img_ref)
        m_ref["page"] = i + 1
        pages_vs_ref.append(m_ref)

        if i < len(d4_pdf_pngs):
            img_pdf = decode_png_rgb(d4_pdf_pngs[i])
            m_pdf_ref = compare_rgb_images(img_pdf, img_ref)
            m_pdf_ref["page"] = i + 1
            pages_pdf_vs_ref.append(m_pdf_ref)

            m_self = compare_rgb_images(img_d4, img_pdf)
            m_self["page"] = i + 1
            pages_png_vs_pdf.append(m_self)

    return {
        "document": rel_doc,
        "dpi": dpi,
        "pages_docx4_png": len(d4_pngs),
        "pages_docx4_pdf": len(d4_pdf_pngs),
        "pages_reference": len(ref_pngs),
        "page_count_match": page_match,
        "docx4_png_vs_reference": pages_vs_ref,
        "docx4_pdf_vs_reference": pages_pdf_vs_ref,
        "docx4_png_vs_docx4_pdf": pages_png_vs_pdf,
    }


def main() -> int:
    parser = argparse.ArgumentParser(
        description="External visual parity verification: docx4 (PNG & PDF) vs headless reference renderer."
    )
    parser.add_argument("--cli", help="Path to docx4 CLI binary")
    parser.add_argument("--dpi", type=int, default=150, help="Rasterization DPI (default: 150)")
    parser.add_argument("--out-dir", default="target/visual-regression", help="Output report directory")
    parser.add_argument("--workers", type=int, default=min(os.cpu_count() or 2, 4), help="Parallel worker processes (default: min(cpus, 4))")
    parser.add_argument("--save-pngs", action="store_true", help="Copy rendered PNGs into out-dir/renders/")
    parser.add_argument("--docs", nargs="*", help="Optional list of .docx/.doc paths relative to repo root")
    parser.add_argument("--include-self-artifacts", action="store_true", help="Also include self-generated showcase docs under artifacts/ (excluded by default)")
    parser.add_argument("--strict-pages", action="store_true", help="Fail if any document page count differs from headless reference renderer")
    parser.add_argument("--strict-dims", action="store_true", help="Fail if any compared page pixel dimensions differ from headless reference renderer")
    parser.add_argument("--max-dim-mismatches", type=int, default=None, help="Fail if compared page dimension mismatches exceed this ceiling")
    parser.add_argument("--baseline", default=None, help="Path to committed visual baseline JSON (e.g. docs/visual-baseline.json) for per-document ratchet gating")
    parser.add_argument(
        "--baseline-profile",
        default="auto",
        choices=["auto", "macos", "linux"],
        help="Platform baseline profile to select from schema v2 visual-baseline.json (default: auto)",
    )
    parser.add_argument(
        "--write-baseline",
        "--update-baseline",
        dest="write_baseline",
        action="store_true",
        help="Write measured per-document metrics to --baseline (or docs/visual-baseline.json) with monotonic guard",
    )
    parser.add_argument(
        "--allow-regression",
        action="store_true",
        help="Allow --write-baseline to lower existing per-doc baselines or drop entries (requires --reason)",
    )
    parser.add_argument(
        "--reason",
        default="",
        help="Mandatory non-empty justification when passing --allow-regression with --write-baseline",
    )
    parser.add_argument("--max-ssim-drop", type=float, default=0.015, help="Max allowed per-doc SSIM drop below baseline (default: 0.015)")
    parser.add_argument("--max-w16-drop", type=float, default=0.5, help="Max allowed per-doc Whole <=16pp drop below baseline (default: 0.5)")
    parser.add_argument("--max-fg-drop", type=float, default=1.5, help="Max allowed per-doc FG <=16pp drop below baseline (default: 1.5)")
    parser.add_argument("--max-iou-drop", type=float, default=0.02, help="Max allowed per-doc Ink IoU drop below baseline (default: 0.02)")
    parser.add_argument("--min-ssim", type=float, default=None, help="Fail if mean Whole SSIM falls below threshold")
    parser.add_argument("--min-fg-w16", type=float, default=None, help="Fail if mean FG within16 pct falls below threshold")
    parser.add_argument("--min-fg-w16-1px", type=float, default=None, help="Fail if mean FG +/-1px within16 pct falls below threshold")
    parser.add_argument("--min-w16", type=float, default=None, help="Fail if mean Whole within16 pct falls below threshold")
    parser.add_argument("--min-ink-iou", type=float, default=None, help="Fail if mean Ink IoU falls below threshold")
    parser.add_argument("--min-doc-ssim", type=float, default=None, help="Per-document floor: fail if ANY document mean SSIM falls below threshold")
    parser.add_argument("--min-doc-w16", type=float, default=None, help="Per-document floor: fail if ANY document mean Whole within16 pct falls below threshold")
    parser.add_argument("--min-doc-fg-w16", type=float, default=None, help="Per-document floor: fail if ANY document mean FG within16 pct falls below threshold")
    parser.add_argument("--min-doc-ink-iou", type=float, default=None, help="Per-document floor: fail if ANY document mean Ink IoU falls below threshold")
    args = parser.parse_args()

    root = pathlib.Path(__file__).resolve().parent.parent
    font_dir = root / "assets/fonts"
    out_dir = (root / args.out_dir).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)

    soffice = find_executable(["soffice"])
    pdftoppm = find_executable(["pdftoppm"])
    if not soffice:
        sys.exit("ERROR: `soffice` headless reference renderer not found in PATH")
    if not pdftoppm:
        sys.exit("ERROR: `pdftoppm` (poppler-utils) not found in PATH")

    cli = find_docx4_cli(root, args.cli)
    if args.docs:
        doc_list = list(args.docs)
    else:
        doc_list = list(DEFAULT_DOCUMENTS)
        if args.include_self_artifacts:
            doc_list.extend(SELF_ARTIFACT_DOCUMENTS)

    results = []
    page_mismatches = 0

    with tempfile.TemporaryDirectory(prefix="docx4_vparity_") as tmp_str:
        tasks = [
            (
                rel_doc,
                str(root),
                soffice,
                pdftoppm,
                str(cli),
                str(font_dir),
                args.dpi,
                str(out_dir),
                args.save_pngs,
                tmp_str,
            )
            for rel_doc in doc_list
        ]
        workers = max(1, min(args.workers, len(tasks)))
        if workers == 1:
            results = [_evaluate_single_document(t) for t in tasks]
        else:
            with concurrent.futures.ProcessPoolExecutor(max_workers=workers) as ex:
                results = list(ex.map(_evaluate_single_document, tasks))
        page_mismatches = sum(1 for r in results if not r["page_count_match"])

    all_pages_ref = [
        m for r in results for m in r["docx4_png_vs_reference"]
    ]
    n_pages = max(len(all_pages_ref), 1)
    exact_dim_matches = sum(1 for m in all_pages_ref if m.get("dim_match", m["dims_a"] == m["dims_b"]))
    dim_mismatches = len(all_pages_ref) - exact_dim_matches
    true_zero_lsb_pages = sum(
        1
        for m in all_pages_ref
        if m["exact_diff_px"] == 0 and m.get("dim_match", m["dims_a"] == m["dims_b"])
    )
    blank_pages_docx4 = sum(1 for m in all_pages_ref if m.get("is_blank_a", False))
    blank_pages_reference = sum(1 for m in all_pages_ref if m.get("is_blank_b", False))
    non_blank_pages = [
        m for m in all_pages_ref if not (m.get("is_blank_a", False) and m.get("is_blank_b", False))
    ]
    n_nb = max(len(non_blank_pages), 1)
    mean_w16 = round(sum(m["within16_pct"] for m in all_pages_ref) / n_pages, 3)
    mean_exact = round(sum(m["exact_match_pct"] for m in all_pages_ref) / n_pages, 3)
    mean_mae = round(sum(m["mae"] for m in all_pages_ref) / n_pages, 4)
    mean_ssim = round(sum(m["ssim"] for m in all_pages_ref) / n_pages, 4)
    mean_fg_exact = round(sum(m["fg_exact_pct"] for m in non_blank_pages) / n_nb, 3)
    mean_fg_w16 = round(sum(m["fg_within16_pct"] for m in non_blank_pages) / n_nb, 3)
    mean_fg_w16_1px = round(sum(m["fg_within16_1px_pct"] for m in non_blank_pages) / n_nb, 3)
    mean_fg_ssim = round(sum(m["fg_ssim"] for m in non_blank_pages) / n_nb, 4)
    mean_ink_iou = round(sum(m["ink_iou"] for m in non_blank_pages) / n_nb, 4)

    doc_summaries = []
    for r in results:
        pages = r["docx4_png_vs_reference"]
        if not pages:
            continue
        np_doc = len(pages)
        doc_summaries.append(
            {
                "document": r["document"],
                "pages_docx4": r["pages_docx4_png"],
                "pages_reference": r["pages_reference"],
                "mean_ssim": round(sum(p["ssim"] for p in pages) / np_doc, 4),
                "mean_exact_match_pct": round(sum(p["exact_match_pct"] for p in pages) / np_doc, 3),
                "mean_within16_pct": round(sum(p["within16_pct"] for p in pages) / np_doc, 3),
                "mean_fg_exact_pct": round(sum(p["fg_exact_pct"] for p in pages) / np_doc, 3),
                "mean_fg_within16_pct": round(sum(p["fg_within16_pct"] for p in pages) / np_doc, 3),
                "mean_fg_within16_1px_pct": round(sum(p["fg_within16_1px_pct"] for p in pages) / np_doc, 3),
                "mean_ink_iou": round(sum(p["ink_iou"] for p in pages) / np_doc, 4),
                "dim_mismatches": sum(1 for p in pages if not p.get("dim_match", p["dims_a"] == p["dims_b"])),
            }
        )

    worst_ssim = min(doc_summaries, key=lambda d: d["mean_ssim"]) if doc_summaries else None
    worst_w16 = min(doc_summaries, key=lambda d: d["mean_within16_pct"]) if doc_summaries else None
    worst_fg_w16 = min(doc_summaries, key=lambda d: d["mean_fg_within16_pct"]) if doc_summaries else None
    worst_iou = min(doc_summaries, key=lambda d: d["mean_ink_iou"]) if doc_summaries else None

    summary = {
        "dpi": args.dpi,
        "documents_tested": len(results),
        "pages_compared": len(all_pages_ref),
        "page_count_matches": sum(1 for r in results if r["page_count_match"]),
        "page_count_mismatches": page_mismatches,
        "exact_dim_matches": exact_dim_matches,
        "dim_mismatches": dim_mismatches,
        "true_zero_lsb_pages": true_zero_lsb_pages,
        "blank_pages_docx4": blank_pages_docx4,
        "blank_pages_reference": blank_pages_reference,
        "non_blank_pages_compared": len(non_blank_pages),
        "aggregates": {
            "mean_exact_match_pct": mean_exact,
            "mean_within16_pct": mean_w16,
            "mean_mae": mean_mae,
            "mean_ssim": mean_ssim,
            "mean_fg_exact_pct": mean_fg_exact,
            "mean_fg_within16_pct": mean_fg_w16,
            "mean_fg_within16_1px_pct": mean_fg_w16_1px,
            "mean_fg_ssim": mean_fg_ssim,
            "mean_ink_iou": mean_ink_iou,
        },
        "per_document_floors": {
            "min_doc_ssim": worst_ssim,
            "min_doc_within16_pct": worst_w16,
            "min_doc_fg_within16_pct": worst_fg_w16,
            "min_doc_ink_iou": worst_iou,
        },
        "results": results,
    }

    json_path = out_dir / "visual_parity_report.json"
    json_path.write_text(json.dumps(summary, indent=2), encoding="utf-8")

    # Render Markdown table & print to stdout
    lines = [
        f"# docx4 Visual Parity Report ({args.dpi} DPI vs Headless Reference Renderer)",
        "",
        "| Document | Page | Pages (d4/Ref) | Whole Exact | Whole <=16 | Whole MAE | Whole SSIM | FG Exact | FG <=16 | FG +/-1px | Ink IoU | FG MAE | FG SSIM | d4 PNG vs PDF Diff px |",
        "| :--- | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for r in results:
        for idx, m in enumerate(r["docx4_png_vs_reference"]):
            self_diff = (
                r["docx4_png_vs_docx4_pdf"][idx]["exact_diff_px"]
                if idx < len(r["docx4_png_vs_docx4_pdf"])
                else -1
            )
            lines.append(
                f"| `{r['document']}` | P{m['page']} | {r['pages_docx4_png']} vs {r['pages_reference']} "
                f"| {m['exact_match_pct']:.2f}% | {m['within16_pct']:.2f}% | {m['mae']:.2f} | {m['ssim']:.4f} "
                f"| {m['fg_exact_pct']:.2f}% | {m['fg_within16_pct']:.2f}% | {m['fg_within16_1px_pct']:.2f}% | {m['ink_iou']:.4f} "
                f"| {m['fg_mae']:.2f} | {m['fg_ssim']:.4f} "
                f"| {self_diff:,} |"
            )

    lines.append("")
    lines.append(
        f"**Aggregates ({len(results)} docs, {len(all_pages_ref)} pages, "
        f"page match {summary['page_count_matches']}/{len(results)}, "
        f"exact dims {exact_dim_matches}/{len(all_pages_ref)}, "
        f"true 0-LSB pages {true_zero_lsb_pages}/{len(all_pages_ref)}, "
        f"blank pages d4={blank_pages_docx4}/ref={blank_pages_reference})**: "
        f"Whole Exact={mean_exact:.2f}%, Whole <=16={mean_w16:.2f}%, Whole MAE={mean_mae:.4f}, Whole SSIM={mean_ssim:.4f}, "
        f"FG Exact={mean_fg_exact:.2f}%, FG <=16={mean_fg_w16:.2f}%, "
        f"FG +/-1px={mean_fg_w16_1px:.2f}%, Ink IoU={mean_ink_iou:.4f}, FG SSIM={mean_fg_ssim:.4f}"
    )
    if worst_ssim and worst_w16 and worst_fg_w16 and worst_iou:
        lines.append(
            f"**Per-document floors**: "
            f"min SSIM={worst_ssim['mean_ssim']:.4f} (`{worst_ssim['document']}`), "
            f"min Whole <=16={worst_w16['mean_within16_pct']:.2f}% (`{worst_w16['document']}`), "
            f"min FG <=16={worst_fg_w16['mean_fg_within16_pct']:.2f}% (`{worst_fg_w16['document']}`), "
            f"min Ink IoU={worst_iou['mean_ink_iou']:.4f} (`{worst_iou['document']}`)"
        )

    md_text = "\n".join(lines) + "\n"
    (out_dir / "visual_parity_report.md").write_text(md_text, encoding="utf-8")
    print(md_text)
    print(f"Saved JSON report to {json_path}")

    active_profile = args.baseline_profile
    if active_profile == "auto":
        active_profile = "linux" if sys.platform.startswith("linux") else "macos"

    if args.write_baseline:
        base_target = (root / (args.baseline or "docs/visual-baseline.json")).resolve()
        base_target.parent.mkdir(parents=True, exist_ok=True)
        existing_profiles: Dict[str, object] = {}
        old_data: Dict[str, object] = {}
        if base_target.is_file():
            try:
                old_data = json.loads(base_target.read_text(encoding="utf-8"))
                if isinstance(old_data.get("profiles"), dict):
                    existing_profiles = dict(old_data["profiles"])
            except Exception:
                existing_profiles = {}
                old_data = {}
        cur_docs_map = {
            ds["document"]: {
                "pages": ds["pages_reference"],
                "ssim": ds["mean_ssim"],
                "within16_pct": ds["mean_within16_pct"],
                "fg_within16_pct": ds["mean_fg_within16_pct"],
                "fg_within16_1px_pct": ds["mean_fg_within16_1px_pct"],
                "ink_iou": ds["mean_ink_iou"],
            }
            for ds in doc_summaries
        }

        # Monotonic baseline guard: refuse to lower existing per-doc baselines or drop entries
        # unless `--allow-regression --reason "..."` is explicitly provided.
        old_profile_docs: Dict[str, Dict[str, object]] = {}
        if active_profile in existing_profiles and isinstance(existing_profiles[active_profile], dict):
            old_profile_docs = existing_profiles[active_profile].get("documents", {}) or {}
        elif isinstance(old_data.get("documents"), dict) and not existing_profiles:
            old_profile_docs = old_data.get("documents", {}) or {}

        mono_violations: List[str] = []
        for old_doc, old_vals in sorted(old_profile_docs.items()):
            if old_doc not in cur_docs_map:
                mono_violations.append(
                    f"dropped baseline document `{old_doc}` (profile={active_profile})"
                )
                continue
            cur_vals = cur_docs_map[old_doc]
            if int(cur_vals["pages"]) != int(old_vals["pages"]):
                mono_violations.append(
                    f"pages drift on `{old_doc}`: {cur_vals['pages']} != {old_vals['pages']}"
                )
            for metric_key in ("ssim", "within16_pct", "fg_within16_pct", "ink_iou"):
                old_v = float(old_vals[metric_key])
                cur_v = float(cur_vals[metric_key])
                if cur_v + 1e-6 < old_v:
                    mono_violations.append(
                        f"lowered `{old_doc}` {metric_key}: {cur_v} < existing baseline {old_v}"
                    )

        if mono_violations:
            if not args.allow_regression or not args.reason.strip():
                print(
                    f"FAIL: MONOTONIC_BASELINE_GUARD=BLOCKED profile={active_profile} violations={len(mono_violations)}",
                    file=sys.stderr,
                )
                for v in mono_violations:
                    print(f"  - {v}", file=sys.stderr)
                print(
                    'Refusing to lower or drop existing baseline entries. Pass --allow-regression --reason "<justification>" to override.',
                    file=sys.stderr,
                )
                return 1
            print(
                f"MONOTONIC_BASELINE_GUARD=OVERRIDE profile={active_profile} "
                f"violations={len(mono_violations)} reason={args.reason.strip()!r}",
                file=sys.stderr,
            )

        existing_profiles[active_profile] = {
            "aggregates": summary["aggregates"],
            "documents": cur_docs_map,
        }
        # Prefer CI-enforced `linux` profile at top-level when available.
        primary_key = "linux" if "linux" in existing_profiles else active_profile
        top_agg = existing_profiles[primary_key]["aggregates"]
        top_docs = existing_profiles[primary_key]["documents"]
        baseline_payload = {
            "schema_version": 2,
            "dpi": args.dpi,
            "documents_count": len(doc_summaries),
            "pages_compared": len(all_pages_ref),
            "exact_dim_matches": exact_dim_matches,
            "dim_mismatches": dim_mismatches,
            "true_zero_lsb_pages": true_zero_lsb_pages,
            "default_ratchet_epsilons": {
                "max_ssim_drop": args.max_ssim_drop,
                "max_w16_drop": args.max_w16_drop,
                "max_fg_drop": args.max_fg_drop,
                "max_iou_drop": args.max_iou_drop,
            },
            "aggregates": top_agg,
            "documents": top_docs,
            "profiles": existing_profiles,
        }
        if mono_violations and args.allow_regression and args.reason.strip():
            baseline_payload["last_regression_override"] = {
                "profile": active_profile,
                "reason": args.reason.strip(),
                "violations_count": len(mono_violations),
            }
        base_target.write_text(json.dumps(baseline_payload, indent=2) + "\n", encoding="utf-8", newline="\n")
        print(f"VISUAL_BASELINE=UPDATED profile={active_profile} path={base_target} docs={len(doc_summaries)}")

    failures: List[str] = []
    if args.baseline and not args.write_baseline:
        base_path = (root / args.baseline).resolve()
        if not base_path.is_file():
            failures.append(f"missing visual baseline file: {base_path}")
        else:
            bdata = json.loads(base_path.read_text(encoding="utf-8"))
            profiles = bdata.get("profiles")
            if isinstance(profiles, dict) and active_profile in profiles:
                bdocs: Dict[str, Dict[str, object]] = profiles[active_profile].get("documents", {})
                selected_profile = active_profile
            else:
                bdocs = bdata.get("documents", {})
                selected_profile = "default"
            print(f"VISUAL_BASELINE_PROFILE={selected_profile} docs={len(bdocs)}")
            cur_by_doc = {ds["document"]: ds for ds in doc_summaries}
            for bdoc, bvals in bdocs.items():
                if bdoc not in cur_by_doc:
                    failures.append(f"baseline document `{bdoc}` was not evaluated in this run")
                    continue
                cur = cur_by_doc[bdoc]
                if cur["pages_docx4"] != bvals["pages"]:
                    failures.append(
                        f"ratchet `{bdoc}` pages={cur['pages_docx4']} != baseline {bvals['pages']}"
                    )
                if cur["mean_ssim"] < float(bvals["ssim"]) - args.max_ssim_drop:
                    failures.append(
                        f"ratchet `{bdoc}` ssim={cur['mean_ssim']:.4f} < baseline {float(bvals['ssim']):.4f} - {args.max_ssim_drop:.4f}"
                    )
                if cur["mean_within16_pct"] < float(bvals["within16_pct"]) - args.max_w16_drop:
                    failures.append(
                        f"ratchet `{bdoc}` within16={cur['mean_within16_pct']:.3f}% < baseline {float(bvals['within16_pct']):.3f}% - {args.max_w16_drop:.3f}pp"
                    )
                if cur["mean_fg_within16_pct"] < float(bvals["fg_within16_pct"]) - args.max_fg_drop:
                    failures.append(
                        f"ratchet `{bdoc}` fg_w16={cur['mean_fg_within16_pct']:.3f}% < baseline {float(bvals['fg_within16_pct']):.3f}% - {args.max_fg_drop:.3f}pp"
                    )
                if cur["mean_ink_iou"] < float(bvals["ink_iou"]) - args.max_iou_drop:
                    failures.append(
                        f"ratchet `{bdoc}` ink_iou={cur['mean_ink_iou']:.4f} < baseline {float(bvals['ink_iou']):.4f} - {args.max_iou_drop:.4f}"
                    )
    if args.strict_pages and page_mismatches > 0:
        failures.append(f"page_count_mismatches={page_mismatches} > 0 (--strict-pages)")
    if args.strict_dims and dim_mismatches > 0:
        failures.append(f"dim_mismatches={dim_mismatches} > 0 (--strict-dims)")
    if args.max_dim_mismatches is not None and dim_mismatches > args.max_dim_mismatches:
        failures.append(f"dim_mismatches={dim_mismatches} > {args.max_dim_mismatches} (--max-dim-mismatches)")
    if args.min_ssim is not None and mean_ssim < args.min_ssim:
        failures.append(f"mean_ssim={mean_ssim:.4f} < {args.min_ssim:.4f} (--min-ssim)")
    if args.min_w16 is not None and mean_w16 < args.min_w16:
        failures.append(f"mean_within16_pct={mean_w16:.3f} < {args.min_w16:.3f} (--min-w16)")
    if args.min_fg_w16 is not None and mean_fg_w16 < args.min_fg_w16:
        failures.append(f"mean_fg_within16_pct={mean_fg_w16:.3f} < {args.min_fg_w16:.3f} (--min-fg-w16)")
    if args.min_fg_w16_1px is not None and mean_fg_w16_1px < args.min_fg_w16_1px:
        failures.append(
            f"mean_fg_within16_1px_pct={mean_fg_w16_1px:.3f} < {args.min_fg_w16_1px:.3f} (--min-fg-w16-1px)"
        )
    if args.min_ink_iou is not None and mean_ink_iou < args.min_ink_iou:
        failures.append(f"mean_ink_iou={mean_ink_iou:.4f} < {args.min_ink_iou:.4f} (--min-ink-iou)")
    for ds in doc_summaries:
        if args.min_doc_ssim is not None and ds["mean_ssim"] < args.min_doc_ssim:
            failures.append(
                f"doc `{ds['document']}` mean_ssim={ds['mean_ssim']:.4f} < {args.min_doc_ssim:.4f} (--min-doc-ssim)"
            )
        if args.min_doc_w16 is not None and ds["mean_within16_pct"] < args.min_doc_w16:
            failures.append(
                f"doc `{ds['document']}` mean_within16_pct={ds['mean_within16_pct']:.3f} < {args.min_doc_w16:.3f} (--min-doc-w16)"
            )
        if args.min_doc_fg_w16 is not None and ds["mean_fg_within16_pct"] < args.min_doc_fg_w16:
            failures.append(
                f"doc `{ds['document']}` mean_fg_within16_pct={ds['mean_fg_within16_pct']:.3f} < {args.min_doc_fg_w16:.3f} (--min-doc-fg-w16)"
            )
        if args.min_doc_ink_iou is not None and ds["mean_ink_iou"] < args.min_doc_ink_iou:
            failures.append(
                f"doc `{ds['document']}` mean_ink_iou={ds['mean_ink_iou']:.4f} < {args.min_doc_ink_iou:.4f} (--min-doc-ink-iou)"
            )
    if failures:
        for f in failures:
            print(f"FAIL: {f}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
