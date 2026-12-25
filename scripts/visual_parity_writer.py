#!/usr/bin/env python3
"""External Visual Parity Harness: docx4 (PNG & PDF) vs Headless LibreOffice Writer.

Zero external Python packages (pure Python 3 stdlib).
Auto-discovers `soffice`/`libreoffice` and `pdftoppm`, renders showcase and real
upstream corpus `.docx` documents at 150 DPI, and reports whole-page AND
foreground-only (ink-union) exact 0-LSB, within-16-LSB, MAE, SSIM, page-count
parity, and docx4-PNG vs docx4-PDF consistency.
"""

import argparse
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
    "artifacts/docx4_phase5_reference.docx",
    "artifacts/docx4_phase2_showcase.docx",
    "tests/corpus/poi_word_samples/61745.docx",
    "tests/corpus/poi_word_samples/chartex.docx",
    "tests/corpus/poi_word_samples/DiffFirstPageHeadFoot.docx",
    "tests/corpus/word_real_samples/spec_shp-inline-shape-access.docx",
    "tests/corpus/word_real_samples/unit_having-images.docx",
    "tests/corpus/word_real_samples/spec_tbl-props.docx",
    "tests/corpus/docx_rs_samples/fixtures__insert_table__insert_table.docx",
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
    fg_sum_abs_err = 0

    ink_a = 0
    ink_b = 0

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
            if is_ia or is_ib:
                fg_union += 1
                fg_sum_abs_err += err_sum
                if max_d == 0:
                    fg_exact += 1
                    fg_within16 += 1
                elif max_d <= 16:
                    fg_within16 += 1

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

    return {
        "dims_a": [wa, ha],
        "dims_b": [wb, hb],
        "compared_px": total_px,
        "exact_diff_px": total_px - exact_match,
        "exact_match_pct": round(100.0 * exact_match / max(total_px, 1), 3),
        "within16_pct": round(100.0 * within16_match / max(total_px, 1), 3),
        "mae": round(whole_mae, 4),
        "ssim": round(ssim_sum / max(blocks, 1), 4),
        "ink_a_pct": round(100.0 * ink_a / max(total_px, 1), 3),
        "ink_b_pct": round(100.0 * ink_b / max(total_px, 1), 3),
        "fg_union_px": fg_union,
        "fg_exact_pct": round(100.0 * fg_exact / max(fg_union, 1), 3) if fg_union else 100.0,
        "fg_within16_pct": round(100.0 * fg_within16 / max(fg_union, 1), 3) if fg_union else 100.0,
        "fg_mae": round(fg_mae, 4),
        "fg_ssim": round(fg_ssim_sum / max(fg_blocks, 1), 4) if fg_blocks else 1.0,
    }


def run_checked(cmd: List[str], env: Optional[Dict[str, str]] = None, cwd: Optional[pathlib.Path] = None) -> None:
    res = subprocess.run(cmd, env=env, cwd=str(cwd) if cwd else None, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(
            f"command failed ({res.returncode}): {' '.join(cmd)}\nstdout:\n{res.stdout}\nstderr:\n{res.stderr}"
        )


def render_libreoffice_pages(
    soffice: str,
    pdftoppm: str,
    doc_path: pathlib.Path,
    work_dir: pathlib.Path,
    dpi: int,
) -> List[pathlib.Path]:
    lo_dir = work_dir / "lo"
    lo_profile = work_dir / "lo_profile"
    lo_dir.mkdir(parents=True, exist_ok=True)
    lo_profile.mkdir(parents=True, exist_ok=True)

    run_checked(
        [
            soffice,
            "--headless",
            "--nologo",
            "--nodefault",
            "--norestore",
            f"-env:UserInstallation=file://{lo_profile}",
            "--convert-to",
            "pdf",
            "--outdir",
            str(lo_dir),
            str(doc_path),
        ]
    )
    pdfs = sorted(lo_dir.glob("*.pdf"))
    if not pdfs:
        raise RuntimeError(f"LibreOffice did not produce a PDF for {doc_path}")

    png_prefix = lo_dir / "page"
    run_checked([pdftoppm, "-png", "-r", str(dpi), str(pdfs[0]), str(png_prefix)])
    return sorted(lo_dir.glob("page-*.png"))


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


def main() -> int:
    parser = argparse.ArgumentParser(
        description="External visual parity verification: docx4 (PNG & PDF) vs headless LibreOffice Writer."
    )
    parser.add_argument("--cli", help="Path to docx4 CLI binary")
    parser.add_argument("--dpi", type=int, default=150, help="Rasterization DPI (default: 150)")
    parser.add_argument("--out-dir", default="target/visual-regression", help="Output report directory")
    parser.add_argument("--save-pngs", action="store_true", help="Copy rendered PNGs into out-dir/renders/")
    parser.add_argument("--docs", nargs="*", help="Optional list of .docx paths relative to repo root")
    parser.add_argument("--strict-pages", action="store_true", help="Fail if any document page count differs from LibreOffice")
    args = parser.parse_args()

    root = pathlib.Path(__file__).resolve().parent.parent
    font_dir = root / "assets/fonts"
    out_dir = (root / args.out_dir).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)

    soffice = find_executable(["soffice", "libreoffice"])
    pdftoppm = find_executable(["pdftoppm"])
    if not soffice:
        sys.exit("ERROR: neither `soffice` nor `libreoffice` found in PATH")
    if not pdftoppm:
        sys.exit("ERROR: `pdftoppm` (poppler-utils) not found in PATH")

    cli = find_docx4_cli(root, args.cli)
    doc_list = args.docs if args.docs else DEFAULT_DOCUMENTS

    results = []
    page_mismatches = 0

    with tempfile.TemporaryDirectory(prefix="docx4_vparity_") as tmp_str:
        tmp_root = pathlib.Path(tmp_str)
        for rel_doc in doc_list:
            doc_path = (root / rel_doc).resolve()
            if not doc_path.is_file():
                print(f"SKIP missing: {rel_doc}", file=sys.stderr)
                continue
            slug = rel_doc.replace("/", "__").replace(".docx", "")
            work = tmp_root / slug
            work.mkdir(parents=True, exist_ok=True)

            lo_pngs = render_libreoffice_pages(soffice, pdftoppm, doc_path, work, args.dpi)
            d4_pngs, d4_pdf_pngs = render_docx4_pages(cli, pdftoppm, doc_path, work, args.dpi, font_dir)

            if args.save_pngs:
                rdir = out_dir / "renders" / slug
                rdir.mkdir(parents=True, exist_ok=True)
                for p in lo_pngs:
                    shutil.copy2(p, rdir / f"lo_{p.name}")
                for p in d4_pngs:
                    shutil.copy2(p, rdir / f"docx4_{p.name}")
                for p in d4_pdf_pngs:
                    shutil.copy2(p, rdir / f"docx4pdf_{p.name}")

            page_match = len(d4_pngs) == len(lo_pngs)
            if not page_match:
                page_mismatches += 1

            pages_vs_lo = []
            pages_pdf_vs_lo = []
            pages_png_vs_pdf = []

            for i in range(min(len(d4_pngs), len(lo_pngs))):
                img_d4 = decode_png_rgb(d4_pngs[i])
                img_lo = decode_png_rgb(lo_pngs[i])
                m_lo = compare_rgb_images(img_d4, img_lo)
                m_lo["page"] = i + 1
                pages_vs_lo.append(m_lo)

                if i < len(d4_pdf_pngs):
                    img_pdf = decode_png_rgb(d4_pdf_pngs[i])
                    m_pdf_lo = compare_rgb_images(img_pdf, img_lo)
                    m_pdf_lo["page"] = i + 1
                    pages_pdf_vs_lo.append(m_pdf_lo)

                    m_self = compare_rgb_images(img_d4, img_pdf)
                    m_self["page"] = i + 1
                    pages_png_vs_pdf.append(m_self)

            results.append(
                {
                    "document": rel_doc,
                    "dpi": args.dpi,
                    "pages_docx4_png": len(d4_pngs),
                    "pages_docx4_pdf": len(d4_pdf_pngs),
                    "pages_libreoffice": len(lo_pngs),
                    "page_count_match": page_match,
                    "docx4_png_vs_libreoffice": pages_vs_lo,
                    "docx4_pdf_vs_libreoffice": pages_pdf_vs_lo,
                    "docx4_png_vs_docx4_pdf": pages_png_vs_pdf,
                }
            )

    summary = {
        "dpi": args.dpi,
        "documents_tested": len(results),
        "page_count_matches": sum(1 for r in results if r["page_count_match"]),
        "page_count_mismatches": page_mismatches,
        "results": results,
    }

    json_path = out_dir / "visual_parity_report.json"
    json_path.write_text(json.dumps(summary, indent=2), encoding="utf-8")

    # Render Markdown table & print to stdout
    lines = [
        f"# docx4 Visual Parity Report ({args.dpi} DPI vs Headless LibreOffice Writer)",
        "",
        "| Document | Page | Pages (d4/LO) | Whole Exact | Whole <=16 | Whole MAE | Whole SSIM | FG Exact | FG <=16 | FG MAE | FG SSIM | d4 PNG vs PDF Diff px |",
        "| :--- | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for r in results:
        for idx, m in enumerate(r["docx4_png_vs_libreoffice"]):
            self_diff = (
                r["docx4_png_vs_docx4_pdf"][idx]["exact_diff_px"]
                if idx < len(r["docx4_png_vs_docx4_pdf"])
                else -1
            )
            lines.append(
                f"| `{r['document']}` | P{m['page']} | {r['pages_docx4_png']} vs {r['pages_libreoffice']} "
                f"| {m['exact_match_pct']:.2f}% | {m['within16_pct']:.2f}% | {m['mae']:.2f} | {m['ssim']:.4f} "
                f"| {m['fg_exact_pct']:.2f}% | {m['fg_within16_pct']:.2f}% | {m['fg_mae']:.2f} | {m['fg_ssim']:.4f} "
                f"| {self_diff:,} |"
            )

    md_text = "\n".join(lines) + "\n"
    (out_dir / "visual_parity_report.md").write_text(md_text, encoding="utf-8")
    print(md_text)
    print(f"Saved JSON report to {json_path}")

    if args.strict_pages and page_mismatches > 0:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
