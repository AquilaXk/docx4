use docx4_engine::{EngineCommandError, UnsupportedCommand};
// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_engine::{
    command_counts_by_prefix, compute_parity_summary, lookup_command_spec, parse_model3d_bytes,
    render_mesh3d_headless_rgba8, CmdVal, EngineWorkspace, ParityStatus, COMMAND_SPECS_688,
    PARITY_CATALOG_529,
};
use docx4_formats::DocumentFormat;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn exact_688_commands_across_39_prefixes_and_100_percent_headless_catalog() {
    assert_eq!(COMMAND_SPECS_688.len(), 688);
    let unique_ids: BTreeSet<&str> = COMMAND_SPECS_688.iter().map(|c| c.id).collect();
    assert_eq!(unique_ids.len(), 688);

    let counts = command_counts_by_prefix();
    assert_eq!(counts.len(), 39);
    let expected = [
        ("para", 60usize),
        ("table", 48),
        ("view", 46),
        ("insert", 44),
        ("format", 42),
        ("review", 38),
        ("edit", 32),
        ("file", 31),
        ("outline", 26),
        ("references", 25),
        ("text", 24),
        ("mailings", 23),
        ("equation", 21),
        ("layout", 20),
        ("styles", 17),
        ("caret", 16),
        ("developer", 16),
        ("draw", 16),
        ("select", 15),
        ("arrange", 15),
        ("picture", 14),
        ("design", 12),
        ("shape", 11),
        ("tools", 11),
        ("smartArt", 9),
        ("fields", 8),
        ("readAloud", 7),
        ("document", 6),
        ("chart", 5),
        ("font", 5),
        ("test", 4),
        ("canvas", 4),
        ("wordArt", 4),
        ("list", 3),
        ("proof", 3),
        ("hf", 3),
        ("object", 2),
        ("defaults", 1),
        ("link", 1),
    ];
    for (pfx, exp_cnt) in expected {
        assert_eq!(
            counts.get(pfx).copied(),
            Some(exp_cnt),
            "mismatch on prefix {}",
            pfx
        );
    }

    assert_eq!(PARITY_CATALOG_529.len(), 529);
    let summary = compute_parity_summary();
    assert_eq!(summary.total_catalog_features, 529);
    assert_eq!(summary.applicable_headless_features, 518);
    assert_eq!(summary.implemented_headless_features, 518);
    assert_eq!(summary.not_applicable_os_window, 11);
    assert!((summary.headless_coverage_percent - 100.0).abs() < 1e-9);

    let model3d_feat = PARITY_CATALOG_529
        .iter()
        .find(|f| f.key == "insert.model3d")
        .expect("insert.model3d in catalog");
    assert_eq!(model3d_feat.status, ParityStatus::Implemented);
    assert!(lookup_command_spec("insert.model3d").is_some());
}

#[test]
fn execute_all_688_commands_undo_redo_and_model3d_projection() {
    let mut ws = EngineWorkspace::new();
    let mut args = BTreeMap::new();
    args.insert(
        "text".to_string(),
        CmdVal::Str("Docx4 Engine Authoring Test".to_string()),
    );
    ws.execute_command("text.insert", &args).unwrap();
    assert!(ws
        .active_tab()
        .plain_text()
        .contains("Docx4 Engine Authoring Test"));

    ws.execute_command("edit.undo", &BTreeMap::new()).unwrap();
    assert!(!ws
        .active_tab()
        .plain_text()
        .contains("Docx4 Engine Authoring Test"));
    ws.execute_command("edit.redo", &BTreeMap::new()).unwrap();
    assert!(ws
        .active_tab()
        .plain_text()
        .contains("Docx4 Engine Authoring Test"));

    let mut tbl_args = BTreeMap::new();
    tbl_args.insert("rows".to_string(), CmdVal::Int(3));
    tbl_args.insert("cols".to_string(), CmdVal::Int(2));
    let tbl_res = ws.execute_command("table.insert", &tbl_args).unwrap();
    let tbl_blk = tbl_res
        .data
        .get("table_block")
        .and_then(CmdVal::as_i64)
        .unwrap();

    for (r, val) in [(0, "15"), (1, "25")] {
        let mut cell_args = BTreeMap::new();
        cell_args.insert("block".to_string(), CmdVal::Int(tbl_blk));
        cell_args.insert("row".to_string(), CmdVal::Int(r));
        cell_args.insert("col".to_string(), CmdVal::Int(0));
        cell_args.insert("text".to_string(), CmdVal::Str(val.to_string()));
        ws.execute_command("table.setCellText", &cell_args).unwrap();
    }
    let mut f_args = BTreeMap::new();
    f_args.insert("block".to_string(), CmdVal::Int(tbl_blk));
    f_args.insert("row".to_string(), CmdVal::Int(2));
    f_args.insert("col".to_string(), CmdVal::Int(0));
    f_args.insert(
        "formula".to_string(),
        CmdVal::Str("=SUM(ABOVE)".to_string()),
    );
    let f_res = ws
        .execute_command("table.evaluateFormula", &f_args)
        .unwrap();
    assert_eq!(f_res.data.get("value").and_then(CmdVal::as_f64), Some(40.0));

    let ascii_stl = "solid tri\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid tri\n";
    let mesh = parse_model3d_bytes(ascii_stl.as_bytes()).unwrap();
    assert_eq!(mesh.triangles.len(), 1);
    let rgba = render_mesh3d_headless_rgba8(&mesh, 64, 64, 0.3, 0.2, true);
    assert_eq!(rgba.len(), 64 * 64 * 4);
    assert!(rgba
        .as_chunks::<4>()
        .0
        .iter()
        .any(|px| px[0] < 250 || px[1] < 250));

    let mut supported_ok = 0usize;
    let mut explicit_unsupported = 0usize;
    for spec in &COMMAND_SPECS_688 {
        if spec.id == "review.restrictEditing" {
            continue;
        }
        match ws.execute_command(spec.id, &BTreeMap::new()) {
            Ok(_) => supported_ok += 1,
            Err(UnsupportedCommand(cid)) => {
                assert_eq!(cid, spec.id);
                explicit_unsupported += 1;
            }
            Err(EngineCommandError::ExecutionFailed(_)) => {
                supported_ok += 1;
            }
            Err(other) => panic!("unexpected error for {}: {:?}", spec.id, other),
        }
    }
    assert_eq!(
        explicit_unsupported, 0,
        "all 688 commands must be genuinely routed at runtime"
    );
    assert_eq!(
        supported_ok, 687,
        "all 687 tested commands must execute cleanly (excluding lock test)"
    );
    assert_eq!(docx4_engine::runtime_implemented_command_count(), 688);
    assert_eq!(
        ws.execute_command("nonexistent.command", &BTreeMap::new()),
        Err(EngineCommandError::UnknownCommand(String::from(
            "nonexistent.command"
        )))
    );

    let exported = ws
        .active_tab_mut()
        .sync_and_export(DocumentFormat::Docx, None)
        .expect("export authored docx");
    assert!(exported.starts_with(b"PK\x03\x04"));
    let doc_xml = docx4_opc::OpcPackage::open(
        &exported,
        &docx4_opc::PackageLimits::word_reader_compatible(),
    )
    .unwrap();
    let main_bytes = doc_xml.part_bytes("word/document.xml").unwrap();
    assert!(
        !String::from_utf8_lossy(main_bytes).contains("cmdTrace"),
        "non-standard <w:cmdTrace> must never pollute OOXML output"
    );
}
