use docx4_opc::zip64_preflight::build_deterministic_zip64_archive;
use docx4_validate::png_jpeg_gif_bmp_probe::probe_bmp_stream_deep;
use docx4_validate::tiff_bigtiff_probe::{probe_tiff_or_bigtiff, TiffVariant};
use docx4_validate::webp_emf_wmf_cgm_probe::probe_binary_cgm_stream;
use docx4_validate::{run_deep_bundle_from_bytes, ValidationProfile, WordConformanceTier};

#[test]
fn classic_tiff_and_bigtiff_64bit_probes_detect_cycles_and_valid_headers() {
    let mut classic = Vec::new();
    classic.extend_from_slice(b"II");
    classic.extend_from_slice(&42u16.to_le_bytes());
    classic.extend_from_slice(&8u32.to_le_bytes());
    classic.extend_from_slice(&2u16.to_le_bytes());
    classic.extend_from_slice(&256u16.to_le_bytes());
    classic.extend_from_slice(&4u16.to_le_bytes());
    classic.extend_from_slice(&1u32.to_le_bytes());
    classic.extend_from_slice(&640u32.to_le_bytes());
    classic.extend_from_slice(&257u16.to_le_bytes());
    classic.extend_from_slice(&4u16.to_le_bytes());
    classic.extend_from_slice(&1u32.to_le_bytes());
    classic.extend_from_slice(&480u32.to_le_bytes());
    classic.extend_from_slice(&0u32.to_le_bytes());

    let p = probe_tiff_or_bigtiff(&classic).expect("valid classic tiff");
    assert_eq!(p.variant, TiffVariant::Classic32LittleEndian);
    assert_eq!(p.width, 640);
    assert_eq!(p.height, 480);

    let mut cyclic = classic.clone();
    let tail = cyclic.len() - 4;
    cyclic[tail..tail + 4].copy_from_slice(&8u32.to_le_bytes());
    assert!(probe_tiff_or_bigtiff(&cyclic).is_err());

    let mut bigtiff = Vec::new();
    bigtiff.extend_from_slice(b"II");
    bigtiff.extend_from_slice(&43u16.to_le_bytes());
    bigtiff.extend_from_slice(&8u16.to_le_bytes());
    bigtiff.extend_from_slice(&0u16.to_le_bytes());
    bigtiff.extend_from_slice(&16u64.to_le_bytes());
    bigtiff.extend_from_slice(&2u64.to_le_bytes());
    bigtiff.extend_from_slice(&256u16.to_le_bytes());
    bigtiff.extend_from_slice(&4u16.to_le_bytes());
    bigtiff.extend_from_slice(&1u64.to_le_bytes());
    bigtiff.extend_from_slice(&1200u32.to_le_bytes());
    bigtiff.extend_from_slice(&0u32.to_le_bytes());
    bigtiff.extend_from_slice(&257u16.to_le_bytes());
    bigtiff.extend_from_slice(&4u16.to_le_bytes());
    bigtiff.extend_from_slice(&1u64.to_le_bytes());
    bigtiff.extend_from_slice(&900u32.to_le_bytes());
    bigtiff.extend_from_slice(&0u32.to_le_bytes());
    bigtiff.extend_from_slice(&0u64.to_le_bytes());

    let bp = probe_tiff_or_bigtiff(&bigtiff).expect("valid bigtiff");
    assert_eq!(bp.variant, TiffVariant::BigTiff64LittleEndian);
    assert_eq!(bp.width, 1200);
    assert_eq!(bp.height, 900);
}

#[test]
fn binary_cgm_and_bmp_stream_probes_verify_headers_and_eof() {
    let cgm = [0x00u8, 0x22, b'O', b'K', 0x00, 0x40];
    let cp = probe_binary_cgm_stream(&cgm).expect("valid binary CGM");
    assert_eq!(cp.format, "cgm");
    assert!(cp.clean_eof);
    assert_eq!(cp.record_or_chunk_count, 2);

    let mut bmp = vec![0u8; 54 + 16];
    bmp[0] = b'B';
    bmp[1] = b'M';
    bmp[2..6].copy_from_slice(&70u32.to_le_bytes());
    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&2i32.to_le_bytes());
    bmp[22..26].copy_from_slice(&2i32.to_le_bytes());
    bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
    bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
    let bdiag = probe_bmp_stream_deep(&bmp).expect("valid 2x2 24bpp BMP");
    assert_eq!(bdiag.width, 2);
    assert_eq!(bdiag.height, 2);
}

#[test]
fn deep_bundle_validates_omml_fractions_smartart_cycles_and_chart_axes() {
    let ct = "<?xml version=\"1.0\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
<Override PartName=\"/word/charts/chart1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>\
<Override PartName=\"/word/diagrams/data1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.diagramData+xml\"/>\
</Types>";
    let rels = "<?xml version=\"1.0\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
</Relationships>";
    let doc_rels = "<?xml version=\"1.0\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdCh\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart\" Target=\"charts/chart1.xml\"/>\
<Relationship Id=\"rIdDg\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramData\" Target=\"diagrams/data1.xml\"/>\
</Relationships>";
    let doc_xml = "<?xml version=\"1.0\"?>\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\">\
<w:body><w:p><m:oMath><m:f><m:num><m:r><m:t>1</m:t></m:r></m:num></m:f></m:oMath></w:p></w:body></w:document>";
    let broken_chart = "<?xml version=\"1.0\"?>\
<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\">\
<c:chart><c:plotArea><c:barChart><c:axId val=\"10\"/><c:axId val=\"999\"/></c:barChart>\
<c:catAx><c:axId val=\"10\"/><c:scaling><c:min val=\"50\"/><c:max val=\"10\"/></c:scaling></c:catAx>\
</c:plotArea></c:chart></c:chartSpace>";
    let cyclic_dgm = "<?xml version=\"1.0\"?>\
<dgm:dataModel xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\">\
<dgm:ptLst><dgm:pt modelId=\"n1\" type=\"doc\"/><dgm:pt modelId=\"n2\" type=\"node\"/></dgm:ptLst>\
<dgm:cxnLst>\
<dgm:cxn modelId=\"c1\" type=\"parOf\" srcId=\"n1\" destId=\"n2\"/>\
<dgm:cxn modelId=\"c2\" type=\"parOf\" srcId=\"n2\" destId=\"n1\"/>\
</dgm:cxnLst></dgm:dataModel>";

    let zip = build_deterministic_zip64_archive(
        &[
            ("[Content_Types].xml".to_string(), ct.as_bytes().to_vec()),
            ("_rels/.rels".to_string(), rels.as_bytes().to_vec()),
            ("word/document.xml".to_string(), doc_xml.as_bytes().to_vec()),
            (
                "word/_rels/document.xml.rels".to_string(),
                doc_rels.as_bytes().to_vec(),
            ),
            (
                "word/charts/chart1.xml".to_string(),
                broken_chart.as_bytes().to_vec(),
            ),
            (
                "word/diagrams/data1.xml".to_string(),
                cyclic_dgm.as_bytes().to_vec(),
            ),
        ],
        false,
    );

    let (rep, bundle_opt) = run_deep_bundle_from_bytes(&zip, ValidationProfile::AuthoringPreSave);
    let bundle = bundle_opt.expect("bundle");
    assert_eq!(bundle.omml_arity.fractions_checked, 1);
    assert!(bundle.smartart_graphs.cyclic_parent_chains_detected >= 1);
    assert_eq!(rep.worst_tier, WordConformanceTier::EditRefusedCorrupt);
    assert!(rep
        .findings
        .iter()
        .any(|f| f.code == "OMML_FRAC_SLOT_MISSING"));
    assert!(rep
        .findings
        .iter()
        .any(|f| f.code == "CHART_PLOT_DANGLING_AXID"));
    assert!(rep
        .findings
        .iter()
        .any(|f| f.code == "CHART_AXIS_MIN_GTE_MAX"));
    assert!(rep
        .findings
        .iter()
        .any(|f| f.code == "SMARTART_PAROF_CYCLE"));
}
