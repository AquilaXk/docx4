// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;

use docx4_model::{
    FontSlots, Justification, ModelBorderEdge, ParagraphBorders, ParagraphProps, RunProps,
    TabLeaderKind, TabStopKind, TabStopSpec, UnderlineSpec, VertAlignRun,
};
use docx4_style::{
    apply_color_transforms, compute_minimal_style_delta, descendants_of, detect_style_cycles,
    diff_paragraph_props, diff_run_props, lowest_common_ancestor, rebase_style_onto,
    resolve_auto_foreground_hex, resolve_style_chain_checked, solve_table_cell_regions,
    topological_style_order, validate_style_graph, ColorTransformOp, MaskedParagraphAccumulator,
    MaskedRunAccumulator, ParagraphPropsMask, ResolvedThemeRgba, RunPropsMask, StyleCascadeCache,
    StyleCascadeCacheConfig, StyleDef, StyleGraphIssue, StyleKind, StyleSheet, TableCellContext,
    TableConditionRegion, TableGridPosition, TableRegionMask, TblLookMask, ThemeColorMap,
    ThemeEffectPrimitive, ThemeFontCascade, ThemeFormatScheme, ThemePalette,
};
use docx4_units::{HalfPt, ToggleBitset16, Twip};
use docx4_xml::{XmlElement, XmlNode};

fn make_rich_sheet() -> StyleSheet {
    let mut sheet = StyleSheet::default();
    sheet.doc_default_p.space_after = Some(Twip(160));
    sheet.doc_default_p.indent_left = Some(Twip(120));
    sheet.doc_default_r.size_hps = Some(HalfPt(22));
    sheet.doc_default_r.color_hex = Some("111111".to_string());
    sheet.doc_default_r.fonts = Some(FontSlots {
        ascii: Some("Calibri".to_string()),
        east_asia: Some("Malgun Gothic".to_string()),
        ..FontSlots::default()
    });
    sheet.default_paragraph_style = Some("Normal".to_string());

    sheet.styles.insert(
        "Normal".to_string(),
        StyleDef {
            style_id: "Normal".to_string(),
            kind: Some(StyleKind::Paragraph),
            based_on: None,
            is_default: true,
            p_pr: ParagraphProps {
                space_after: Some(Twip(200)),
                justification: Some(Justification::Start),
                ..ParagraphProps::default()
            },
            r_pr: RunProps {
                size_hps: Some(HalfPt(24)),
                ..RunProps::default()
            },
            table_conditionals: HashMap::new(),
        },
    );

    let mut heading1_r = RunProps {
        size_hps: Some(HalfPt(32)),
        color_hex: Some("2F5496".to_string()),
        ..RunProps::default()
    };
    heading1_r.toggles.set(ToggleBitset16::BOLD, Some(true));
    sheet.styles.insert(
        "Heading1".to_string(),
        StyleDef {
            style_id: "Heading1".to_string(),
            kind: Some(StyleKind::Paragraph),
            based_on: Some("Normal".to_string()),
            is_default: false,
            p_pr: ParagraphProps {
                keep_next: Some(true),
                space_before: Some(Twip(240)),
                ..ParagraphProps::default()
            },
            r_pr: heading1_r,
            table_conditionals: HashMap::new(),
        },
    );

    let mut heading2_r = RunProps {
        size_hps: Some(HalfPt(26)),
        ..RunProps::default()
    };
    heading2_r.toggles.set(ToggleBitset16::ITALIC, Some(true));
    sheet.styles.insert(
        "Heading2".to_string(),
        StyleDef {
            style_id: "Heading2".to_string(),
            kind: Some(StyleKind::Paragraph),
            based_on: Some("Heading1".to_string()),
            is_default: false,
            p_pr: ParagraphProps {
                indent_left: Some(Twip(360)),
                ..ParagraphProps::default()
            },
            r_pr: heading2_r,
            table_conditionals: HashMap::new(),
        },
    );

    let mut char_strong = RunProps::default();
    char_strong.toggles.set(ToggleBitset16::BOLD, Some(true));
    char_strong.color_hex = Some("C00000".to_string());
    sheet.styles.insert(
        "Strong".to_string(),
        StyleDef {
            style_id: "Strong".to_string(),
            kind: Some(StyleKind::Character),
            based_on: None,
            is_default: false,
            p_pr: ParagraphProps::default(),
            r_pr: char_strong,
            table_conditionals: HashMap::new(),
        },
    );

    let mut tbl_conds = HashMap::new();
    let mut first_row_r = RunProps {
        color_hex: Some("FFFFFF".to_string()),
        ..RunProps::default()
    };
    first_row_r.toggles.set(ToggleBitset16::BOLD, Some(true));
    tbl_conds.insert(
        TableConditionRegion::FirstRow,
        (
            ParagraphProps {
                shading_fill_hex: Some("4472C4".to_string()),
                ..ParagraphProps::default()
            },
            first_row_r,
        ),
    );
    tbl_conds.insert(
        TableConditionRegion::NwCell,
        (
            ParagraphProps {
                shading_fill_hex: Some("1F4E79".to_string()),
                ..ParagraphProps::default()
            },
            RunProps {
                color_hex: Some("FFD966".to_string()),
                ..RunProps::default()
            },
        ),
    );
    tbl_conds.insert(
        TableConditionRegion::Band1Horz,
        (
            ParagraphProps {
                shading_fill_hex: Some("D9E1F2".to_string()),
                ..ParagraphProps::default()
            },
            RunProps::default(),
        ),
    );
    sheet.styles.insert(
        "GridTable4".to_string(),
        StyleDef {
            style_id: "GridTable4".to_string(),
            kind: Some(StyleKind::Table),
            based_on: None,
            is_default: false,
            p_pr: ParagraphProps {
                space_after: Some(Twip(0)),
                ..ParagraphProps::default()
            },
            r_pr: RunProps {
                size_hps: Some(HalfPt(18)),
                ..RunProps::default()
            },
            table_conditionals: tbl_conds,
        },
    );

    sheet
}

#[test]
fn bitmasks_track_overrides_and_skip_redundant_layers_in_o1() {
    let direct_r = RunProps {
        size_hps: Some(HalfPt(28)),
        color_hex: Some("00FF00".to_string()),
        bold: Some(true),
        ..RunProps::default()
    };
    let mask_d = RunPropsMask::from_run_props(&direct_r);
    assert!(mask_d.contains(RunPropsMask::from_bits(
        RunPropsMask::SIZE_HPS | RunPropsMask::COLOR | RunPropsMask::TOGGLE_BOLD
    )));
    assert_eq!(mask_d.count_overrides(), 3);

    let redundant_layer = RunProps {
        size_hps: Some(HalfPt(16)),
        color_hex: Some("FF0000".to_string()),
        ..RunProps::default()
    };
    let mask_red = RunPropsMask::from_run_props(&redundant_layer);
    let mut acc = MaskedRunAccumulator::new();
    acc.apply_fallback_layer(&direct_r, mask_d);
    acc.apply_fallback_layer(&redundant_layer, mask_red);
    assert_eq!(acc.skipped_layers(), 1);
    let out = acc.into_props();
    assert_eq!(out.size_hps, Some(HalfPt(28)));
    assert_eq!(out.color_hex.as_deref(), Some("00FF00"));

    let p1 = ParagraphProps {
        space_before: Some(Twip(120)),
        tabs: vec![TabStopSpec {
            kind: TabStopKind::Left,
            pos: Twip(720),
            leader: TabLeaderKind::None,
        }],
        ..ParagraphProps::default()
    };
    let p2 = ParagraphProps {
        space_before: Some(Twip(40)),
        tabs: vec![TabStopSpec {
            kind: TabStopKind::Clear,
            pos: Twip(720),
            leader: TabLeaderKind::None,
        }],
        ..ParagraphProps::default()
    };
    let mut p_acc = MaskedParagraphAccumulator::new();
    p_acc.apply_fallback_layer(&p2, ParagraphPropsMask::from_para_props(&p2));
    p_acc.apply_fallback_layer(&p1, ParagraphPropsMask::from_para_props(&p1));
    let merged_p = p_acc.into_props();
    assert_eq!(merged_p.space_before, Some(Twip(40)));
    assert!(merged_p.tabs.is_empty());

    let union_m = mask_d | RunPropsMask::from_bits(RunPropsMask::UNDERLINE);
    assert_eq!((union_m - mask_d).bits(), RunPropsMask::UNDERLINE);
    assert_eq!(union_m.iter_bits().count(), 4);
}

#[test]
fn cascade_resolution_preserves_xor_toggles_and_table_precedence() {
    let sheet = make_rich_sheet();
    let look = TblLookMask::from_bits(
        TblLookMask::FIRST_ROW | TblLookMask::FIRST_COLUMN | TblLookMask::NO_VBAND,
    );
    let nw_pos = TableGridPosition::new(0, 0, 4, 3);
    let (p_nw, r_nw) = sheet.resolve_table_cell(
        Some("GridTable4"),
        look,
        nw_pos,
        &ParagraphProps::default(),
        &RunProps::default(),
    );
    assert_eq!(p_nw.shading_fill_hex.as_deref(), Some("1F4E79"));
    assert_eq!(r_nw.color_hex, "FFD966");
    assert!(r_nw.bold);

    let p_h2 = ParagraphProps {
        style_id: Some("Heading2".to_string()),
        ..ParagraphProps::default()
    };
    let r_strong = RunProps {
        style_id: Some("Strong".to_string()),
        ..RunProps::default()
    };
    let resolved = sheet.resolve_run(&p_h2, &r_strong, None);
    assert!(!resolved.bold);
    assert!(resolved.italic);
    assert_eq!(resolved.size_hps, HalfPt(26));
    assert_eq!(resolved.color_hex, "C00000");

    let r_direct_bold = RunProps {
        style_id: Some("Strong".to_string()),
        bold: Some(true),
        ..RunProps::default()
    };
    assert!(sheet.resolve_run(&p_h2, &r_direct_bold, None).bold);
}

#[test]
fn style_cascade_cache_enforces_budget_cost_eviction_and_epoch_invalidation() {
    let mut sheet = make_rich_sheet();
    let cfg = StyleCascadeCacheConfig {
        max_entries: 3,
        max_memory_bytes: 8192,
        cost_weight: 0.85,
        recency_weight: 0.15,
    };
    let mut cache = StyleCascadeCache::new(cfg);

    let p_simple = ParagraphProps::default();
    let p_deep = ParagraphProps {
        style_id: Some("Heading2".to_string()),
        ..ParagraphProps::default()
    };
    let active = [TableConditionRegion::FirstRow, TableConditionRegion::NwCell];
    let tctx = TableCellContext {
        table_style_id: Some("GridTable4"),
        active_regions: &active,
    };

    let r1 = cache.get_or_resolve_run(&sheet, &p_deep, &RunProps::default(), Some(tctx));
    let r1_hit = cache.get_or_resolve_run(&sheet, &p_deep, &RunProps::default(), Some(tctx));
    assert_eq!(r1, r1_hit);
    assert_eq!(cache.metrics().run_hits, 1);
    assert_eq!(cache.metrics().run_misses, 1);

    let p_simple_res = cache.get_or_resolve_paragraph(&sheet, &p_simple, None);
    assert_eq!(p_simple_res.space_after, Twip(200));
    let p_deep_res = cache.get_or_resolve_paragraph(&sheet, &p_deep, None);
    assert_eq!(p_deep_res.indent_left, Twip(360));
    let p_other = ParagraphProps {
        style_id: Some("Heading1".to_string()),
        space_before: Some(Twip(99)),
        ..ParagraphProps::default()
    };
    let p_other_res = cache.get_or_resolve_paragraph(&sheet, &p_other, None);
    assert_eq!(p_other_res.space_before, Twip(99));
    assert!(cache.metrics().entry_count <= 3);
    assert!(cache.metrics().evictions_capacity >= 1);
    assert!(cache.metrics().estimated_bytes <= 8192);

    let r1_still_cached =
        cache.get_or_resolve_run(&sheet, &p_deep, &RunProps::default(), Some(tctx));
    assert_eq!(r1, r1_still_cached);
    assert_eq!(cache.metrics().run_hits, 2);

    let removed = cache.invalidate_style("Heading1");
    assert!(removed <= 1);
    let prev_epoch = cache.epoch();
    sheet.doc_default_r.size_hps = Some(HalfPt(30));
    let r_after_mut = cache.get_or_resolve_run(&sheet, &p_simple, &RunProps::default(), None);
    assert_eq!(cache.epoch(), prev_epoch + 1);
    assert_eq!(r_after_mut.size_hps, HalfPt(24));
    assert!(cache.metrics().epoch_invalidations >= 1);
}

#[test]
fn style_graph_detects_cycles_mismatches_toposort_and_minimal_deltas() {
    let mut sheet = make_rich_sheet();
    let report = validate_style_graph(&sheet);
    assert!(report.is_valid());
    assert_eq!(report.max_depth, 2);
    assert_eq!(
        descendants_of(&sheet, "Normal"),
        vec!["Heading1", "Heading2"]
    );
    assert_eq!(
        lowest_common_ancestor(&sheet, "Heading1", "Heading2").as_deref(),
        Some("Heading1")
    );

    let (topo, cyclic) = topological_style_order(&sheet);
    assert!(cyclic.is_empty());
    let pos = |id: &str| topo.iter().position(|x| x == id).unwrap();
    assert!(pos("Normal") < pos("Heading1"));
    assert!(pos("Heading1") < pos("Heading2"));

    let diff = compute_minimal_style_delta(&sheet, "Heading2").unwrap();
    assert_eq!(diff.run.minimal_props.size_hps, Some(HalfPt(26)));
    assert_eq!(diff.run.minimal_props.color_hex, None);
    assert_eq!(diff.run.toggle_xor_bits, ToggleBitset16::ITALIC);

    let rebased = rebase_style_onto(&sheet, "Heading2", Some("Normal")).unwrap();
    assert_eq!(rebased.based_on.as_deref(), Some("Normal"));
    assert_eq!(rebased.r_pr.color_hex.as_deref(), Some("2F5496"));
    assert_eq!(rebased.p_pr.keep_next, Some(true));
    assert_eq!(
        rebased.r_pr.toggles.values() & (ToggleBitset16::BOLD | ToggleBitset16::ITALIC),
        ToggleBitset16::BOLD | ToggleBitset16::ITALIC
    );

    sheet.styles.insert(
        "CycA".to_string(),
        StyleDef {
            style_id: "CycA".to_string(),
            kind: Some(StyleKind::Paragraph),
            based_on: Some("CycB".to_string()),
            ..StyleDef::default()
        },
    );
    sheet.styles.insert(
        "CycB".to_string(),
        StyleDef {
            style_id: "CycB".to_string(),
            kind: Some(StyleKind::Paragraph),
            based_on: Some("CycA".to_string()),
            ..StyleDef::default()
        },
    );
    sheet.styles.insert(
        "BrokenChild".to_string(),
        StyleDef {
            style_id: "BrokenChild".to_string(),
            kind: Some(StyleKind::Character),
            based_on: Some("Heading1".to_string()),
            ..StyleDef::default()
        },
    );
    let cycles = detect_style_cycles(&sheet);
    assert_eq!(cycles.len(), 1);
    let checked = resolve_style_chain_checked(&sheet, "CycA");
    assert_eq!(checked.cycle_detected_at.as_deref(), Some("CycA"));

    let bad_report = validate_style_graph(&sheet);
    assert!(!bad_report.is_valid());
    assert!(bad_report.issues.iter().any(
        |i| matches!(i, StyleGraphIssue::KindMismatch { style_id, .. } if style_id == "BrokenChild")
    ));

    let mut parent_p = ParagraphProps {
        space_after: Some(Twip(100)),
        borders: Some(ParagraphBorders {
            top: Some(ModelBorderEdge {
                val: "single".to_string(),
                sz_eighth_pt: 4,
                space_pt: 1,
                color_hex: Some("000000".to_string()),
                theme_color: None,
                theme_tint: None,
                theme_shade: None,
            }),
            ..ParagraphBorders::default()
        }),
        ..ParagraphProps::default()
    };
    let child_p = ParagraphProps {
        space_after: Some(Twip(100)),
        indent_left: Some(Twip(720)),
        ..ParagraphProps::default()
    };
    let pd = diff_paragraph_props(&parent_p, &child_p);
    assert!(pd.changed_mask.contains(ParagraphPropsMask::from_bits(
        ParagraphPropsMask::INDENT_LEFT
    )));
    assert!(pd.cleared_mask.contains(ParagraphPropsMask::from_bits(
        ParagraphPropsMask::BORDER_TOP
    )));
    parent_p.indent_left = Some(Twip(720));
    let rd = diff_run_props(
        &RunProps {
            underline: Some(UnderlineSpec {
                val: "single".to_string(),
                color_hex: None,
                theme_color: None,
                theme_tint: None,
                theme_shade: None,
            }),
            ..RunProps::default()
        },
        &RunProps {
            vert_align: Some(VertAlignRun::Subscript),
            ..RunProps::default()
        },
    );
    assert!(rd
        .changed_mask
        .contains(RunPropsMask::from_bits(RunPropsMask::VERT_ALIGN)));
    assert!(rd
        .cleared_mask
        .contains(RunPropsMask::from_bits(RunPropsMask::UNDERLINE)));
}

#[test]
fn tbl_look_solver_and_theme_cascade_helpers_behave_per_ecma376() {
    let look = TblLookMask::from_bits(
        TblLookMask::FIRST_ROW | TblLookMask::LAST_ROW | TblLookMask::FIRST_COLUMN,
    );
    let xml_el = look.to_xml_element();
    assert_eq!(TblLookMask::parse_xml_element(&xml_el), look);

    let band_row1 = solve_table_cell_regions(
        look,
        TableGridPosition::new(1, 1, 5, 4).with_band_sizes(2, 1),
    );
    assert!(band_row1.contains(TableConditionRegion::Band1Horz));
    assert!(band_row1.contains(TableConditionRegion::Band1Vert));

    let band_row3 = solve_table_cell_regions(
        look,
        TableGridPosition::new(3, 2, 5, 4).with_band_sizes(2, 1),
    );
    assert!(band_row3.contains(TableConditionRegion::Band2Horz));
    assert!(band_row3.contains(TableConditionRegion::Band2Vert));

    let sw = solve_table_cell_regions(look, TableGridPosition::new(4, 0, 5, 4));
    assert!(sw.contains(TableConditionRegion::SwCell));
    assert_eq!(sw.highest_precedence(), Some(TableConditionRegion::SwCell));
    assert_eq!(
        TableRegionMask::from_regions(&[
            TableConditionRegion::SeCell,
            TableConditionRegion::FirstRow
        ])
        .to_ordered_vec(),
        vec![TableConditionRegion::FirstRow, TableConditionRegion::SeCell]
    );

    let shaded = apply_color_transforms(
        [0x44, 0x72, 0xC4],
        &[ColorTransformOp::Shade(0.5), ColorTransformOp::Alpha(0.8)],
    );
    assert_eq!(shaded.r, 0x22);
    assert_eq!(shaded.a, 204);
    let inv = apply_color_transforms([0x10, 0x20, 0x30], &[ColorTransformOp::Inverse]);
    assert_eq!((inv.r, inv.g, inv.b), (0xEF, 0xDF, 0xCF));
    assert_eq!(resolve_auto_foreground_hex(Some("101010")), "FFFFFF");
    assert_eq!(resolve_auto_foreground_hex(Some("FAFAFA")), "000000");
    assert!(
        ResolvedThemeRgba::opaque([0, 0, 0])
            .contrast_ratio(ResolvedThemeRgba::opaque([255, 255, 255]))
            > 20.9
    );

    let mut map_el = XmlElement::new("w:clrSchemeMapping");
    map_el.set_attr("w:bg1", "dark1");
    map_el.set_attr("w:t1", "light1");
    let cmap = ThemeColorMap::from_xml_element(&map_el);
    let pal = ThemePalette::default();
    assert_eq!(cmap.resolve_mapped_rgb("bg1", &pal), Some([0, 0, 0]));
    assert_eq!(cmap.resolve_mapped_rgb("tx1", &pal), Some([255, 255, 255]));

    let mut theme_root = XmlElement::new("a:theme");
    let mut font_scheme = XmlElement::new("a:fontScheme");
    let mut major = XmlElement::new("a:majorFont");
    let mut lat = XmlElement::new("a:latin");
    lat.set_attr("typeface", "Aptos Display");
    let mut hang = XmlElement::new("a:font");
    hang.set_attr("script", "Hang");
    hang.set_attr("typeface", "Pretendard");
    major.children.push(XmlNode::Element(lat));
    major.children.push(XmlNode::Element(hang));
    font_scheme.children.push(XmlNode::Element(major));
    theme_root.children.push(XmlNode::Element(font_scheme));

    let mut fmt_scheme = XmlElement::new("a:fmtScheme");
    fmt_scheme.set_attr("name", "Office");
    let mut eff_lst = XmlElement::new("a:effectStyleLst");
    let mut es = XmlElement::new("a:effectStyle");
    let mut elst = XmlElement::new("a:effectLst");
    let mut glow = XmlElement::new("a:glow");
    glow.set_attr("rad", "63500");
    let mut sc = XmlElement::new("a:schemeClr");
    sc.set_attr("val", "accent1");
    glow.children.push(XmlNode::Element(sc));
    elst.children.push(XmlNode::Element(glow));
    es.children.push(XmlNode::Element(elst));
    eff_lst.children.push(XmlNode::Element(es));
    fmt_scheme.children.push(XmlNode::Element(eff_lst));
    theme_root.children.push(XmlNode::Element(fmt_scheme));

    let fc = ThemeFontCascade::parse_theme_root(
        &theme_root,
        &docx4_style::ThemeFonts::word_modern_defaults(),
    );
    assert_eq!(fc.resolve_for_script(true, "Hang"), "Pretendard");
    assert_eq!(fc.resolve_for_script(true, "Latn"), "Aptos Display");

    let fs = ThemeFormatScheme::parse_theme_root(&theme_root, &pal);
    let first_eff = fs.effect_style_by_idx(1).unwrap();
    assert_eq!(
        first_eff.effects[0],
        ThemeEffectPrimitive::Glow {
            rad_emu: 63500,
            color_hex: "4472C4".to_string(),
        }
    );
}

#[test]
fn run_props_mask_bitwise_algebra_and_toggle_presence_bits() {
    let mut r = RunProps::default();
    r.toggles.set(ToggleBitset16::BOLD, Some(true));
    r.toggles.set(ToggleBitset16::ITALIC, Some(false));
    r.toggles.set(ToggleBitset16::STRIKE, Some(true));
    r.size_hps = Some(HalfPt(24));
    r.theme_color = Some("accent1".to_string());
    r.theme_tint = Some(0x80);

    let m = RunPropsMask::from_run_props(&r);
    assert_eq!(
        m.toggle_presence_bits(),
        ToggleBitset16::BOLD | ToggleBitset16::ITALIC | ToggleBitset16::STRIKE
    );
    let comp = !m;
    assert!((m & comp).is_empty());
    assert_eq!((m | comp).bits(), RunPropsMask::ALL_DEFINED);
    assert_eq!((m ^ m).bits(), 0);
    assert!(m.intersects(RunPropsMask::from_bits(RunPropsMask::THEME_TINT)));
    assert!(!m.intersects(RunPropsMask::from_bits(RunPropsMask::HIGHLIGHT)));
}

#[test]
fn paragraph_props_mask_borders_tabs_and_early_skip_counters() {
    let high = ParagraphProps {
        keep_next: Some(true),
        space_before: Some(Twip(120)),
        space_after: Some(Twip(240)),
        indent_left: Some(Twip(360)),
        ..ParagraphProps::default()
    };
    let low_redundant = ParagraphProps {
        keep_next: Some(false),
        space_before: Some(Twip(60)),
        ..ParagraphProps::default()
    };
    let low_fresh = ParagraphProps {
        indent_right: Some(Twip(180)),
        ..ParagraphProps::default()
    };

    let mut acc = MaskedParagraphAccumulator::new();
    acc.apply_fallback_layer(&high, ParagraphPropsMask::from_para_props(&high));
    acc.apply_fallback_layer(
        &low_redundant,
        ParagraphPropsMask::from_para_props(&low_redundant),
    );
    assert_eq!(acc.skipped_layers(), 1);
    acc.apply_fallback_layer(&low_fresh, ParagraphPropsMask::from_para_props(&low_fresh));
    assert_eq!(acc.skipped_layers(), 1);
    assert!(acc.resolved().contains(ParagraphPropsMask::from_bits(
        ParagraphPropsMask::KEEP_NEXT | ParagraphPropsMask::INDENT_RIGHT
    )));
    let merged = acc.into_props();
    assert_eq!(merged.keep_next, Some(true));
    assert_eq!(merged.indent_right, Some(Twip(180)));
}

#[test]
fn style_cascade_cache_memory_budget_eviction_and_metrics_rates() {
    let sheet = make_rich_sheet();
    let cfg = StyleCascadeCacheConfig {
        max_entries: 64,
        max_memory_bytes: 950,
        cost_weight: 0.6,
        recency_weight: 0.4,
    };
    let mut cache = StyleCascadeCache::new(cfg);
    assert_eq!(cache.metrics().hit_rate(), 0.0);
    assert_eq!(cache.metrics().avg_entry_bytes(), 0);

    for step in 0..8i32 {
        let p = ParagraphProps {
            space_before: Some(Twip(step * 20)),
            ..ParagraphProps::default()
        };
        let res = cache.get_or_resolve_paragraph(&sheet, &p, None);
        assert_eq!(res.space_before, Twip(step * 20));
    }
    assert!(cache.metrics().estimated_bytes <= 950);
    assert!(cache.metrics().evictions_memory >= 1);
    assert!(cache.metrics().peak_bytes <= 950);
    assert!(cache.metrics().avg_entry_bytes() > 0);
}

#[test]
fn style_cascade_cache_direct_prop_hash_differentiates_variants() {
    let sheet = make_rich_sheet();
    let mut cache = StyleCascadeCache::default();
    let p = ParagraphProps::default();

    let r_small = RunProps {
        size_hps: Some(HalfPt(18)),
        color_hex: Some("112233".to_string()),
        ..RunProps::default()
    };
    let r_large = RunProps {
        size_hps: Some(HalfPt(36)),
        color_hex: Some("445566".to_string()),
        ..RunProps::default()
    };

    let res_small = cache.get_or_resolve_run(&sheet, &p, &r_small, None);
    let res_large = cache.get_or_resolve_run(&sheet, &p, &r_large, None);
    assert_eq!(res_small.size_hps, HalfPt(18));
    assert_eq!(res_large.size_hps, HalfPt(36));
    assert_eq!(cache.metrics().run_misses, 2);

    let res_small_2 = cache.get_or_resolve_run(&sheet, &p, &r_small, None);
    assert_eq!(res_small_2, res_small);
    assert_eq!(cache.metrics().run_hits, 1);
    assert!(cache.metrics().hit_rate() > 0.3);
}

#[test]
fn style_graph_three_node_cycle_self_loop_and_missing_parent_diagnostics() {
    let mut sheet = StyleSheet::default();
    for (id, parent) in [
        ("A", "B"),
        ("B", "C"),
        ("C", "A"),
        ("SelfLoop", "SelfLoop"),
        ("Orphan", "GhostParent"),
    ] {
        sheet.styles.insert(
            id.to_string(),
            StyleDef {
                style_id: id.to_string(),
                kind: Some(StyleKind::Paragraph),
                based_on: Some(parent.to_string()),
                ..StyleDef::default()
            },
        );
    }

    let cycles = detect_style_cycles(&sheet);
    assert_eq!(cycles.len(), 2);
    let report = validate_style_graph(&sheet);
    assert!(report.issues.iter().any(|i| matches!(
        i,
        StyleGraphIssue::MissingBasedOn { style_id, missing_parent }
            if style_id == "Orphan" && missing_parent == "GhostParent"
    )));
    let orphan_chain = resolve_style_chain_checked(&sheet, "Orphan");
    assert_eq!(orphan_chain.missing_parent.as_deref(), Some("GhostParent"));
    let (_, cyclic) = topological_style_order(&sheet);
    assert_eq!(cyclic.len(), 4);
}

#[test]
fn style_graph_duplicate_default_detection_per_kind() {
    let mut sheet = StyleSheet::default();
    for id in ["NormalA", "NormalB"] {
        sheet.styles.insert(
            id.to_string(),
            StyleDef {
                style_id: id.to_string(),
                kind: Some(StyleKind::Paragraph),
                is_default: true,
                ..StyleDef::default()
            },
        );
    }
    let report = validate_style_graph(&sheet);
    assert!(report.issues.iter().any(|i| matches!(
        i,
        StyleGraphIssue::MultipleDefaults { kind: StyleKind::Paragraph, style_ids }
            if style_ids == &vec!["NormalA".to_string(), "NormalB".to_string()]
    )));
}

#[test]
fn style_diff_xor_toggle_roundtrip_reconstructs_effective_target() {
    let mut parent_r = RunProps {
        size_hps: Some(HalfPt(24)),
        ..RunProps::default()
    };
    parent_r.toggles.set(ToggleBitset16::BOLD, Some(true));

    let mut target_r = RunProps {
        size_hps: Some(HalfPt(24)),
        ..RunProps::default()
    };
    target_r.toggles.set(ToggleBitset16::ITALIC, Some(true));

    let delta = diff_run_props(&parent_r, &target_r);
    assert_eq!(
        delta.toggle_xor_bits,
        ToggleBitset16::BOLD | ToggleBitset16::ITALIC
    );
    let resolved_bits = ToggleBitset16::resolve_ecma376_xor(
        ToggleBitset16::empty(),
        ToggleBitset16::empty(),
        parent_r.toggles,
        delta.minimal_props.toggles,
        ToggleBitset16::empty(),
    );
    assert_eq!(resolved_bits, ToggleBitset16::ITALIC);
}

#[test]
fn tbl_look_single_row_single_col_and_disabled_banding_edge_cases() {
    let no_band = TblLookMask::from_bits(
        TblLookMask::FIRST_ROW | TblLookMask::NO_HBAND | TblLookMask::NO_VBAND,
    );
    let mid = solve_table_cell_regions(no_band, TableGridPosition::new(2, 1, 5, 4));
    assert!(mid.contains(TableConditionRegion::WholeTable));
    assert!(!mid.contains(TableConditionRegion::Band1Horz));
    assert!(!mid.contains(TableConditionRegion::Band1Vert));

    let all_edges = TblLookMask::from_bits(
        TblLookMask::FIRST_ROW
            | TblLookMask::LAST_ROW
            | TblLookMask::FIRST_COLUMN
            | TblLookMask::LAST_COLUMN,
    );
    let one_by_one = solve_table_cell_regions(all_edges, TableGridPosition::new(0, 0, 1, 1));
    assert!(one_by_one.contains(TableConditionRegion::NwCell));
    assert!(!one_by_one.contains(TableConditionRegion::LastRow));
    assert!(!one_by_one.contains(TableConditionRegion::LastCol));
}

#[test]
fn theme_color_transforms_lum_sat_hue_complement_gray_gamma_pipeline() {
    let base = [0x44, 0x72, 0xC4];
    let tinted = apply_color_transforms(base, &[ColorTransformOp::Tint(0.5)]);
    assert!(tinted.r > base[0] && tinted.g > base[1] && tinted.b > base[2]);

    let gray = apply_color_transforms(base, &[ColorTransformOp::Grayscale]);
    assert_eq!(gray.r, gray.g);
    assert_eq!(gray.g, gray.b);

    let comp = apply_color_transforms([200, 100, 50], &[ColorTransformOp::Complement]);
    assert_eq!((comp.r, comp.g, comp.b), (50, 150, 200));

    let lum_sat = apply_color_transforms(
        base,
        &[
            ColorTransformOp::LumMod(0.8),
            ColorTransformOp::LumOff(0.1),
            ColorTransformOp::SatMod(0.9),
            ColorTransformOp::HueOff(30.0),
        ],
    );
    assert_eq!(lum_sat.a, 255);
    assert_ne!([lum_sat.r, lum_sat.g, lum_sat.b], base);

    let gamma_rt = apply_color_transforms(
        [128, 64, 192],
        &[ColorTransformOp::Gamma, ColorTransformOp::InvGamma],
    );
    assert!((gamma_rt.r as i16 - 128).abs() <= 2);
}

#[test]
fn theme_font_cascade_script_fallbacks_and_line_style_indexing() {
    let mut root = XmlElement::new("a:theme");
    let mut fmt = XmlElement::new("a:fmtScheme");
    let mut lnlst = XmlElement::new("a:lnStyleLst");
    let mut ln1 = XmlElement::new("a:ln");
    ln1.set_attr("w", "9525");
    ln1.set_attr("cap", "rnd");
    let mut dash = XmlElement::new("a:prstDash");
    dash.set_attr("val", "dash");
    ln1.children.push(XmlNode::Element(dash));
    lnlst.children.push(XmlNode::Element(ln1));
    fmt.children.push(XmlNode::Element(lnlst));
    root.children.push(XmlNode::Element(fmt));

    let fs = ThemeFormatScheme::parse_theme_root(&root, &ThemePalette::default());
    assert!(fs.line_style_by_idx(0).is_none());
    let l1 = fs.line_style_by_idx(1).unwrap();
    assert_eq!(l1.width_emu, 9525);
    assert_eq!(l1.dash_preset, "dash");
    assert_eq!(l1.cap, "rnd");

    let fc = ThemeFontCascade::from_theme_fonts(&docx4_style::ThemeFonts::word_modern_defaults());
    assert_eq!(fc.resolve_for_script(false, "Jpan"), "맑은 고딕");
    assert_eq!(fc.resolve_for_script(true, "Latn"), "Calibri Light");
}
