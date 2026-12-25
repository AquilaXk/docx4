// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration tests for `docx4-pdf` structured `PdfError` APIs
//! (`compile_devicen_spot_colorspace`, `pack_object_stream`, `build_subset_cff`,
//! `build_subset_truetype`, `append_incremental_update`) and PDF 1.7 security/subsetting invariants.

use docx4_pdf::color_management::compile_devicen_spot_colorspace;
use docx4_pdf::security_xref::{compute_deterministic_pdf_id, pack_object_stream};
use docx4_pdf::subset_cff::build_subset_cff;
use docx4_pdf::subset_ttf::build_subset_truetype;
use docx4_pdf::xref_security::{
    append_incremental_update, find_last_startxref, unpack_object_stream,
};
use docx4_pdf::PdfError;
use docx4_ttf::TrueTypeFont;

#[test]
fn devicen_spot_colorspace_returns_structured_pdf_error_on_empty_or_excess_inks() {
    let err_empty: PdfError = compile_devicen_spot_colorspace(&[]).unwrap_err();
    assert!(err_empty.contains("1..=8"));
    let dyn_err: &dyn std::error::Error = &err_empty;
    assert!(dyn_err.to_string().contains("DeviceN"));

    let nine = [
        ("Ink1", [0.1, 0.0, 0.0, 0.0]),
        ("Ink2", [0.2, 0.0, 0.0, 0.0]),
        ("Ink3", [0.3, 0.0, 0.0, 0.0]),
        ("Ink4", [0.4, 0.0, 0.0, 0.0]),
        ("Ink5", [0.5, 0.0, 0.0, 0.0]),
        ("Ink6", [0.6, 0.0, 0.0, 0.0]),
        ("Ink7", [0.7, 0.0, 0.0, 0.0]),
        ("Ink8", [0.8, 0.0, 0.0, 0.0]),
        ("Ink9", [0.9, 0.0, 0.0, 0.0]),
    ];
    let err_many: PdfError = compile_devicen_spot_colorspace(&nine).unwrap_err();
    assert!(err_many.contains("1..=8"));

    let ok = compile_devicen_spot_colorspace(&[
        ("Pantone 286 C", [1.0, 0.66, 0.0, 0.02]),
        ("Warm Red", [0.0, 0.85, 0.90, 0.0]),
    ])
    .expect("valid 2-ink DeviceN");
    let text = String::from_utf8_lossy(&ok);
    assert!(text.contains("/DeviceN [/Pantone_286_C /Warm_Red] /DeviceCMYK"));
    assert!(text.contains("/FunctionType 4"));
}

#[test]
fn pack_and_unpack_object_stream_roundtrip_compressed_and_uncompressed() {
    let objects: Vec<(u32, &[u8])> = vec![
        (
            10,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        ),
        (11, b"<< /Type /Page /MediaBox [0 0 612 792] >>"),
        (12, b"[1 2 3 4 5 6 7 8 9 10]"),
    ];
    let raw_uncomp = pack_object_stream(&objects, false).expect("uncompressed objstm");
    let raw_comp = pack_object_stream(&objects, true).expect("compressed objstm");
    assert!(String::from_utf8_lossy(&raw_comp).contains("/Filter /FlateDecode"));
    assert!(!String::from_utf8_lossy(&raw_uncomp).contains("/Filter /FlateDecode"));

    let s = String::from_utf8_lossy(&raw_uncomp);
    let first: usize = s
        .split("/First ")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let stm_start = raw_uncomp
        .windows(7)
        .position(|w| w == b"stream\n")
        .unwrap()
        + 7;
    let stm_end = raw_uncomp
        .windows(10)
        .rposition(|w| w == b"\nendstream")
        .unwrap();
    let unpacked = unpack_object_stream(&raw_uncomp[stm_start..stm_end], 3, first).expect("unpack");
    assert_eq!(unpacked.len(), 3);
    assert_eq!(unpacked[0].0, 10);
    assert_eq!(unpacked[1].0, 11);
    assert_eq!(unpacked[2].0, 12);
}

#[test]
fn append_incremental_update_returns_pdf_error_without_startxref_and_succeeds_with_valid_base() {
    let err: PdfError =
        append_incremental_update(b"%PDF-1.7\nno xref here", &[], 1, None).unwrap_err();
    assert!(err.contains("startxref"));

    let base = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\nxref\n0 2\n0000000000 65535 f \n0000000009 00000 n \ntrailer\n<< /Size 2 /Root 1 0 R >>\nstartxref\n46\n%%EOF\n";
    assert_eq!(find_last_startxref(base), Some(46));
    let updated = append_incremental_update(
        base,
        &[(2, b"<< /Producer (docx4) >>".to_vec())],
        1,
        Some(2),
    )
    .expect("incremental update");
    let text = String::from_utf8_lossy(&updated);
    assert!(text.contains("/Prev 46"));
    assert!(text.contains("/Info 2 0 R"));
    assert!(find_last_startxref(&updated).unwrap() > 46);
}

#[test]
fn subset_cff_and_truetype_return_structured_pdf_error_on_mismatched_outline_table() {
    let font_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("assets/fonts/Carlito-Regular.ttf");
    let bytes = std::fs::read(&font_path).expect("read Carlito-Regular.ttf");
    let ttf = TrueTypeFont::parse(bytes, 0).expect("parse Carlito");

    // Carlito is TrueType (glyf), NOT CFF: build_subset_cff must return structured PdfError
    let err: PdfError = build_subset_cff(&ttf, &[('A', 1)], "Carlito").unwrap_err();
    assert!(err.contains("CFF"));

    // build_subset_truetype succeeds with typed Result<_, PdfError>
    let gid_a = ttf.glyph_id('A');
    let art = build_subset_truetype(&ttf, &[('A', gid_a)], "Carlito").expect("subset ttf");
    assert!(art.sfnt_bytes.len() > 200);
    assert!(art.subset_font_name.ends_with("+Carlito"));
}

#[test]
fn deterministic_pdf_id_is_stable_and_sensitive_to_inputs() {
    let id1 = compute_deterministic_pdf_id(Some("Report"), 5, 10240);
    let id2 = compute_deterministic_pdf_id(Some("Report"), 5, 10240);
    let id3 = compute_deterministic_pdf_id(Some("Report"), 6, 10240);
    assert_eq!(id1, id2);
    assert_ne!(id1, id3);
}
