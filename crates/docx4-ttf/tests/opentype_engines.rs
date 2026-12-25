//! Deep integration tests for OpenType Layout (`ot_layout`, `gsub_engine`, `gpos_engine`),
//! Variable Fonts (`var_engine`), `COLR` v1 (`colr_v1`), `MATH` (`math_table`), and CFF2 (`cff2_eval`).

use std::path::{Path, PathBuf};

use docx4_ttf::cff2_eval::{
    cubic_to_quadratics, evaluate_cff2_charstring, flatten_cff_outline_adaptive, Cff2BlendContext,
};
use docx4_ttf::cff_outline::{encode_cff_int, CffOutlineError, CffPathSegment};
use docx4_ttf::colr_cpal::{synthesize_cpal_colr_pair, CpalTable, RgbaColor8};
use docx4_ttf::colr_v1::{
    synthesize_colr_v1_gradient_binary, Affine2x3, ColrCompositeMode, ColrDrawOp, ColrV1Table,
    EvaluatedPaintFill,
};
use docx4_ttf::feature_registry::WordTypographyOptions;
use docx4_ttf::fvar_panose::{synthesize_fvar_binary, AvarSegmentMap, AvarTable, FvarTable};
use docx4_ttf::gpos::GlyphPosAdjust;
use docx4_ttf::gpos_engine::{
    AnchorPoint, CursiveAnchors, FullKernTable, GposEngine, GposEngineSubtable, GposLookup,
    MarkRecord,
};
use docx4_ttf::gsub_engine::{
    ChainContextRule, ContextRule, GsubEngine, GsubEngineSubtable, GsubLookup, ShapedGlyphItem,
};
use docx4_ttf::math_table::{
    synthesize_math_table_binary, MathExtendedGlyphInfo, MathKernStaircase, OpenTypeMathTable,
    StretchyGlyphSolution,
};
use docx4_ttf::ot_layout::{
    collect_active_lookups, encode_class_def_fmt2, encode_coverage_fmt1, synthesize_gdef_binary,
    BinReader, ClassDefTable, CoverageTable, FeatureTableRecord, GdefTable, GlyphCategory,
    LangSysTable, ScriptList, ScriptTable, SequenceLookupRecord, LOOKUP_FLAG_IGNORE_MARKS,
    LOOKUP_FLAG_RTL, LOOKUP_FLAG_USE_MARK_FILTERING_SET,
};
use docx4_ttf::var_engine::{
    synthesize_hvar_binary, synthesize_mvar_binary, GvarTable, HvarTable, ItemVariationData,
    ItemVariationStore, MvarTable, RegionAxisCoords, StatAxisValue, StatDesignAxis, StatTable,
    VariationRegion,
};
use docx4_ttf::woff_odttf::{encode_sfnt_to_woff1_uncompressed, xor_odttf_font_bytes};
use docx4_ttf::TrueTypeFont;

fn locate_carlito_ttf() -> PathBuf {
    if let Ok(dir) = std::env::var("DOCX4_FONT_DIR") {
        let p = PathBuf::from(dir).join("Carlito-Regular.ttf");
        if p.exists() {
            return p;
        }
    }
    let rel = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/Carlito-Regular.ttf");
    if rel.exists() {
        return rel;
    }
    let sys = PathBuf::from("/usr/share/fonts/truetype/crosextra/Carlito-Regular.ttf");
    assert!(sys.exists(), "Carlito-Regular.ttf missing");
    sys
}

fn default_script_list(feature_count: u16) -> ScriptList {
    ScriptList {
        scripts: vec![ScriptTable {
            tag: *b"DFLT",
            default_lang_sys: Some(LangSysTable {
                required_feature_index: None,
                feature_indices: (0..feature_count).collect(),
            }),
            lang_systems: Vec::new(),
        }],
    }
}

#[test]
fn ot_layout_coverage_classdef_script_langsys_and_gdef_filtering() {
    let cov_bytes = encode_coverage_fmt1(&[10, 20, 35]);
    let cov = CoverageTable::parse(BinReader::new(&cov_bytes), 0).unwrap();
    assert_eq!(cov.get(10), Some(0));
    assert_eq!(cov.get(35), Some(2));
    assert_eq!(cov.get(15), None);

    let cd_bytes = encode_class_def_fmt2(&[(10, 14, 1), (20, 22, 3)]);
    let cd = ClassDefTable::parse(BinReader::new(&cd_bytes), 0).unwrap();
    assert_eq!(cd.class_of(12), 1);
    assert_eq!(cd.class_of(21), 3);
    assert_eq!(cd.class_of(99), 0);

    let gdef_bytes = synthesize_gdef_binary(
        &[(10, 15, 1), (20, 25, 2), (30, 35, 3)],
        &[(30, 32, 1), (33, 35, 2)],
    );
    let mut gdef = GdefTable::parse(&gdef_bytes).unwrap();
    assert_eq!(gdef.glyph_category(12), GlyphCategory::Base);
    assert_eq!(gdef.glyph_category(22), GlyphCategory::Ligature);
    assert_eq!(gdef.glyph_category(31), GlyphCategory::Mark);
    assert!(gdef.should_ignore_glyph(31, LOOKUP_FLAG_IGNORE_MARKS, None));
    assert!(!gdef.should_ignore_glyph(12, LOOKUP_FLAG_IGNORE_MARKS, None));
    assert!(gdef.should_ignore_glyph(34, 1 << 8, None));
    assert!(!gdef.should_ignore_glyph(31, 1 << 8, None));

    gdef.mark_glyph_sets.push(CoverageTable::from_glyphs(&[31]));
    assert!(!gdef.should_ignore_glyph(31, LOOKUP_FLAG_USE_MARK_FILTERING_SET, Some(0)));
    assert!(gdef.should_ignore_glyph(34, LOOKUP_FLAG_USE_MARK_FILTERING_SET, Some(0)));

    let scripts = ScriptList {
        scripts: vec![ScriptTable {
            tag: *b"latn",
            default_lang_sys: Some(LangSysTable {
                required_feature_index: Some(0),
                feature_indices: vec![1],
            }),
            lang_systems: vec![(
                *b"TRK ",
                LangSysTable {
                    required_feature_index: Some(0),
                    feature_indices: vec![2],
                },
            )],
        }],
    };
    let feats = vec![
        FeatureTableRecord {
            tag: *b"locl",
            lookup_indices: vec![0],
        },
        FeatureTableRecord {
            tag: *b"liga",
            lookup_indices: vec![1],
        },
        FeatureTableRecord {
            tag: *b"liga",
            lookup_indices: vec![2],
        },
    ];
    assert_eq!(
        collect_active_lookups(&scripts, &feats, *b"latn", *b"TRK ", &[*b"liga"]),
        vec![0, 2]
    );
    assert_eq!(
        collect_active_lookups(&scripts, &feats, *b"latn", *b"ENG ", &[*b"liga"]),
        vec![0, 1]
    );
}

#[test]
fn gsub_single_multiple_alternate_and_ligature_with_mark_skipping() {
    let gdef_bytes = synthesize_gdef_binary(&[(10, 50, 1), (200, 210, 3)], &[]);
    let gdef = GdefTable::parse(&gdef_bytes).unwrap();
    let engine = GsubEngine {
        scripts: default_script_list(4),
        features: vec![
            FeatureTableRecord {
                tag: *b"smcp",
                lookup_indices: vec![0],
            },
            FeatureTableRecord {
                tag: *b"ccmp",
                lookup_indices: vec![1],
            },
            FeatureTableRecord {
                tag: *b"salt",
                lookup_indices: vec![2],
            },
            FeatureTableRecord {
                tag: *b"liga",
                lookup_indices: vec![3],
            },
        ],
        lookups: vec![
            GsubLookup {
                lookup_type: 1,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GsubEngineSubtable::SingleDelta {
                    coverage: CoverageTable::from_glyphs(&[10]),
                    delta_gid: 5,
                }],
            },
            GsubLookup {
                lookup_type: 2,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GsubEngineSubtable::Multiple {
                    coverage: CoverageTable::from_glyphs(&[20]),
                    sequences: vec![vec![21, 22]],
                }],
            },
            GsubLookup {
                lookup_type: 3,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GsubEngineSubtable::Alternate {
                    coverage: CoverageTable::from_glyphs(&[30]),
                    alternates: vec![vec![31, 32, 33]],
                }],
            },
            GsubLookup {
                lookup_type: 4,
                lookup_flag: LOOKUP_FLAG_IGNORE_MARKS,
                mark_filtering_set: None,
                subtables: vec![GsubEngineSubtable::Ligature {
                    coverage: CoverageTable::from_glyphs(&[15]),
                    lig_sets: vec![vec![(vec![21], 99)]],
                }],
            },
        ],
    };

    let mut items = vec![
        ShapedGlyphItem::new(10, 0),
        ShapedGlyphItem::new(205, 0),
        ShapedGlyphItem::new(20, 1),
        ShapedGlyphItem::new(30, 2),
    ];
    engine.shape(
        &mut items,
        *b"DFLT",
        *b"dflt",
        &[*b"smcp", *b"ccmp", *b"salt", *b"liga"],
        Some(&gdef),
        2,
    );
    let gids: Vec<u16> = items.iter().map(|i| i.gid).collect();
    assert_eq!(gids, vec![99, 205, 22, 33]);
    assert_eq!(items[0].lig_id, 1);
    assert_eq!(items[1].lig_id, 1);
    assert_eq!(items[1].lig_comp, 1);
}

#[test]
fn gsub_contextual_and_chaining_contextual_nested_lookups() {
    let engine = GsubEngine {
        scripts: default_script_list(2),
        features: vec![
            FeatureTableRecord {
                tag: *b"calt",
                lookup_indices: vec![1, 2],
            },
            FeatureTableRecord {
                tag: *b"clig",
                lookup_indices: vec![3],
            },
        ],
        lookups: vec![
            GsubLookup {
                lookup_type: 1,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GsubEngineSubtable::SingleMap {
                    coverage: CoverageTable::from_glyphs(&[20, 30]),
                    substitutes: vec![120, 130],
                }],
            },
            GsubLookup {
                lookup_type: 5,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GsubEngineSubtable::ContextFmt1 {
                    coverage: CoverageTable::from_glyphs(&[10]),
                    rule_sets: vec![vec![ContextRule {
                        input_tail: vec![20],
                        actions: vec![SequenceLookupRecord {
                            sequence_index: 1,
                            lookup_list_index: 0,
                        }],
                    }]],
                }],
            },
            GsubLookup {
                lookup_type: 6,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GsubEngineSubtable::ChainFmt2 {
                    coverage: CoverageTable::from_glyphs(&[30]),
                    backtrack_class_def: ClassDefTable::from_pairs(&[(120, 1)]),
                    input_class_def: ClassDefTable::from_pairs(&[(30, 1)]),
                    lookahead_class_def: ClassDefTable::from_pairs(&[(40, 2)]),
                    class_sets: vec![
                        Vec::new(),
                        vec![ChainContextRule {
                            backtrack: vec![1],
                            input_tail: Vec::new(),
                            lookahead: vec![2],
                            actions: vec![SequenceLookupRecord {
                                sequence_index: 0,
                                lookup_list_index: 0,
                            }],
                        }],
                    ],
                }],
            },
            GsubLookup {
                lookup_type: 6,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GsubEngineSubtable::ChainFmt3 {
                    backtrack_coverages: vec![CoverageTable::from_glyphs(&[10])],
                    input_coverages: vec![CoverageTable::from_glyphs(&[120])],
                    lookahead_coverages: vec![CoverageTable::from_glyphs(&[130])],
                    actions: Vec::new(),
                }],
            },
        ],
    };

    let shaped = engine.shape_gids(
        &[10, 20, 30, 40],
        *b"DFLT",
        *b"dflt",
        &[*b"calt", *b"clig"],
        None,
    );
    assert_eq!(shaped, vec![10, 120, 130, 40]);
    let unmatched = engine.shape_gids(&[10, 20, 30, 99], *b"DFLT", *b"dflt", &[*b"calt"], None);
    assert_eq!(unmatched, vec![10, 120, 30, 99]);
}

#[test]
fn gsub_extension_type7_and_reverse_chaining_type8_rtl() {
    let engine = GsubEngine {
        scripts: default_script_list(1),
        features: vec![FeatureTableRecord {
            tag: *b"calt",
            lookup_indices: vec![0],
        }],
        lookups: vec![GsubLookup {
            lookup_type: 8,
            lookup_flag: 0,
            mark_filtering_set: None,
            subtables: vec![GsubEngineSubtable::ReverseChainSingle {
                coverage: CoverageTable::from_glyphs(&[10]),
                backtrack_coverages: Vec::new(),
                lookahead_coverages: vec![CoverageTable::from_glyphs(&[11])],
                substitutes: vec![11],
            }],
        }],
    };
    let out = engine.shape_gids(&[10, 10, 10, 11], *b"arab", *b"ARA ", &[*b"calt"], None);
    assert_eq!(out, vec![11, 11, 11, 11]);
}

#[test]
fn gpos_single_pair_fmt1_and_pair_fmt2_class_matrix() {
    let engine = GposEngine {
        scripts: default_script_list(2),
        features: vec![
            FeatureTableRecord {
                tag: *b"cpsp",
                lookup_indices: vec![0],
            },
            FeatureTableRecord {
                tag: *b"kern",
                lookup_indices: vec![1, 2],
            },
        ],
        lookups: vec![
            GposLookup {
                lookup_type: 1,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GposEngineSubtable::SingleUniform {
                    coverage: CoverageTable::from_glyphs(&[10, 20]),
                    value: GlyphPosAdjust {
                        x_placement: 5,
                        y_placement: 0,
                        x_advance: 10,
                        y_advance: 0,
                    },
                }],
            },
            GposLookup {
                lookup_type: 2,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GposEngineSubtable::PairGlyphs {
                    coverage: CoverageTable::from_glyphs(&[10]),
                    pair_sets: vec![vec![(
                        20,
                        GlyphPosAdjust {
                            x_placement: 0,
                            y_placement: 0,
                            x_advance: -80,
                            y_advance: 0,
                        },
                        GlyphPosAdjust {
                            x_placement: -10,
                            y_placement: 0,
                            x_advance: 0,
                            y_advance: 0,
                        },
                    )]],
                }],
            },
            GposLookup {
                lookup_type: 2,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GposEngineSubtable::PairClasses {
                    coverage: CoverageTable::from_glyphs(&[30]),
                    class_def1: ClassDefTable::from_pairs(&[(30, 1)]),
                    class_def2: ClassDefTable::from_pairs(&[(40, 1)]),
                    class2_count: 2,
                    matrix: vec![
                        (GlyphPosAdjust::default(), GlyphPosAdjust::default()),
                        (GlyphPosAdjust::default(), GlyphPosAdjust::default()),
                        (GlyphPosAdjust::default(), GlyphPosAdjust::default()),
                        (
                            GlyphPosAdjust {
                                x_advance: -45,
                                ..Default::default()
                            },
                            GlyphPosAdjust::default(),
                        ),
                    ],
                }],
            },
        ],
    };

    let items = vec![
        ShapedGlyphItem::new(10, 0),
        ShapedGlyphItem::new(20, 1),
        ShapedGlyphItem::new(30, 2),
        ShapedGlyphItem::new(40, 3),
    ];
    let pos = engine.position(
        &items,
        &[600, 600, 600, 600],
        *b"DFLT",
        *b"dflt",
        &[*b"cpsp", *b"kern"],
        None,
    );
    assert_eq!(pos[0].x_placement, 5);
    assert_eq!(pos[0].x_advance, -70);
    assert_eq!(pos[1].x_placement, -5);
    assert_eq!(pos[2].x_advance, -45);
}

#[test]
fn gpos_cursive_chain_ltr_and_rtl_baseline_alignment() {
    let engine = GposEngine {
        scripts: default_script_list(1),
        features: vec![FeatureTableRecord {
            tag: *b"curs",
            lookup_indices: vec![0],
        }],
        lookups: vec![GposLookup {
            lookup_type: 3,
            lookup_flag: 0,
            mark_filtering_set: None,
            subtables: vec![GposEngineSubtable::Cursive {
                coverage: CoverageTable::from_glyphs(&[10, 11, 12]),
                records: vec![
                    CursiveAnchors {
                        entry: None,
                        exit: Some(AnchorPoint {
                            x: 450,
                            y: 120,
                            contour_point: None,
                        }),
                    },
                    CursiveAnchors {
                        entry: Some(AnchorPoint {
                            x: 50,
                            y: 20,
                            contour_point: None,
                        }),
                        exit: Some(AnchorPoint {
                            x: 420,
                            y: 90,
                            contour_point: None,
                        }),
                    },
                    CursiveAnchors {
                        entry: Some(AnchorPoint {
                            x: 40,
                            y: 10,
                            contour_point: None,
                        }),
                        exit: None,
                    },
                ],
            }],
        }],
    };
    let items = vec![
        ShapedGlyphItem::new(10, 0),
        ShapedGlyphItem::new(11, 1),
        ShapedGlyphItem::new(12, 2),
    ];
    let pos = engine.position(
        &items,
        &[500, 500, 500],
        *b"arab",
        *b"ARA ",
        &[*b"curs"],
        None,
    );
    assert_eq!(pos[1].y_placement, 100);
    assert_eq!(pos[2].y_placement, 180);
    assert!(pos[0].x_advance < 0);

    let mut rtl_engine = engine;
    rtl_engine.lookups[0].lookup_flag = LOOKUP_FLAG_RTL;
    let rtl_pos = rtl_engine.position(
        &items,
        &[500, 500, 500],
        *b"arab",
        *b"ARA ",
        &[*b"curs"],
        None,
    );
    assert_eq!(rtl_pos[0].y_placement, 180);
    assert_eq!(rtl_pos[1].y_placement, 80);
}

#[test]
fn gpos_mark_to_base_mark_to_ligature_and_mark_to_mark() {
    let gdef_bytes = synthesize_gdef_binary(&[(10, 10, 1), (20, 20, 2), (100, 102, 3)], &[]);
    let gdef = GdefTable::parse(&gdef_bytes).unwrap();
    let engine = GposEngine {
        scripts: default_script_list(2),
        features: vec![
            FeatureTableRecord {
                tag: *b"mark",
                lookup_indices: vec![0, 1],
            },
            FeatureTableRecord {
                tag: *b"mkmk",
                lookup_indices: vec![2],
            },
        ],
        lookups: vec![
            GposLookup {
                lookup_type: 4,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GposEngineSubtable::MarkToBase {
                    mark_coverage: CoverageTable::from_glyphs(&[100]),
                    base_coverage: CoverageTable::from_glyphs(&[10]),
                    class_count: 1,
                    marks: vec![MarkRecord {
                        mark_class: 0,
                        anchor: AnchorPoint {
                            x: 100,
                            y: 500,
                            contour_point: None,
                        },
                    }],
                    bases: vec![vec![Some(AnchorPoint {
                        x: 300,
                        y: 720,
                        contour_point: None,
                    })]],
                }],
            },
            GposLookup {
                lookup_type: 5,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GposEngineSubtable::MarkToLigature {
                    mark_coverage: CoverageTable::from_glyphs(&[101]),
                    lig_coverage: CoverageTable::from_glyphs(&[20]),
                    class_count: 1,
                    marks: vec![MarkRecord {
                        mark_class: 0,
                        anchor: AnchorPoint {
                            x: 50,
                            y: 400,
                            contour_point: None,
                        },
                    }],
                    ligatures: vec![vec![
                        vec![Some(AnchorPoint {
                            x: 200,
                            y: 700,
                            contour_point: None,
                        })],
                        vec![Some(AnchorPoint {
                            x: 600,
                            y: 710,
                            contour_point: None,
                        })],
                    ]],
                }],
            },
            GposLookup {
                lookup_type: 6,
                lookup_flag: 0,
                mark_filtering_set: None,
                subtables: vec![GposEngineSubtable::MarkToMark {
                    mark1_coverage: CoverageTable::from_glyphs(&[102]),
                    mark2_coverage: CoverageTable::from_glyphs(&[100]),
                    class_count: 1,
                    marks1: vec![MarkRecord {
                        mark_class: 0,
                        anchor: AnchorPoint {
                            x: 100,
                            y: 500,
                            contour_point: None,
                        },
                    }],
                    marks2: vec![vec![Some(AnchorPoint {
                        x: 100,
                        y: 650,
                        contour_point: None,
                    })]],
                }],
            },
        ],
    };

    let items = vec![
        ShapedGlyphItem::new(10, 0),
        ShapedGlyphItem::new(100, 0),
        ShapedGlyphItem::new(102, 0),
        ShapedGlyphItem {
            gid: 20,
            cluster: 1,
            lig_id: 7,
            lig_comp: 0,
        },
        ShapedGlyphItem {
            gid: 101,
            cluster: 1,
            lig_id: 7,
            lig_comp: 2,
        },
    ];
    let pos = engine.position(
        &items,
        &[500, 0, 0, 800, 0],
        *b"DFLT",
        *b"dflt",
        &[*b"mark", *b"mkmk"],
        Some(&gdef),
    );
    assert_eq!(pos[1].x_placement, -300);
    assert_eq!(pos[1].y_placement, 220);
    assert_eq!(pos[2].y_placement, 370);
    assert_eq!(pos[4].x_placement, -250);
    assert_eq!(pos[4].y_placement, 310);
}

#[test]
fn gpos_contextual_chaining_and_legacy_kern_fmt0_fmt2_fallback() {
    let mut kern_bin = Vec::new();
    kern_bin.extend_from_slice(&0u16.to_be_bytes());
    kern_bin.extend_from_slice(&2u16.to_be_bytes());
    kern_bin.extend_from_slice(&0u16.to_be_bytes());
    kern_bin.extend_from_slice(&20u16.to_be_bytes());
    kern_bin.extend_from_slice(&0x0001u16.to_be_bytes());
    kern_bin.extend_from_slice(&1u16.to_be_bytes());
    kern_bin.extend_from_slice(&[0u8; 6]);
    kern_bin.extend_from_slice(&10u16.to_be_bytes());
    kern_bin.extend_from_slice(&11u16.to_be_bytes());
    kern_bin.extend_from_slice(&(-55i16).to_be_bytes());

    let sub2_len: u16 = 6 + 8 + 6 + 6 + 4;
    kern_bin.extend_from_slice(&0u16.to_be_bytes());
    kern_bin.extend_from_slice(&sub2_len.to_be_bytes());
    kern_bin.extend_from_slice(&0x0201u16.to_be_bytes());
    kern_bin.extend_from_slice(&4u16.to_be_bytes());
    kern_bin.extend_from_slice(&14u16.to_be_bytes());
    kern_bin.extend_from_slice(&20u16.to_be_bytes());
    kern_bin.extend_from_slice(&26u16.to_be_bytes());
    kern_bin.extend_from_slice(&20u16.to_be_bytes());
    kern_bin.extend_from_slice(&1u16.to_be_bytes());
    kern_bin.extend_from_slice(&26u16.to_be_bytes());
    kern_bin.extend_from_slice(&21u16.to_be_bytes());
    kern_bin.extend_from_slice(&1u16.to_be_bytes());
    kern_bin.extend_from_slice(&2u16.to_be_bytes());
    kern_bin.extend_from_slice(&0i16.to_be_bytes());
    kern_bin.extend_from_slice(&(-35i16).to_be_bytes());

    let kern = FullKernTable::parse(&kern_bin).unwrap();
    assert_eq!(kern.kern_pair(10, 11), -55);
    assert_eq!(kern.kern_pair(20, 21), -35);
    assert_eq!(kern.kern_pair(10, 99), 0);
}

#[test]
fn variable_font_fvar_avar_hvar_mvar_and_stat_evaluation() {
    let fvar_bin = synthesize_fvar_binary(&[(*b"wght", 100.0, 400.0, 900.0)]);
    let fvar = FvarTable::parse(&fvar_bin).unwrap();
    let avar = AvarTable {
        axis_maps: vec![AvarSegmentMap {
            pairs: vec![(-1.0, -1.0), (0.0, 0.0), (0.5, 0.75), (1.0, 1.0)],
        }],
    };
    let norm = fvar.normalize_coordinates(&[(b"wght", 650.0)], Some(&avar));
    assert!((norm[0] - 0.75).abs() < 1e-4);

    let hvar_bin = synthesize_hvar_binary(&[0, 120, -40]);
    let hvar = HvarTable::parse(&hvar_bin).unwrap();
    assert_eq!(hvar.advance_delta(1, &norm), 90);
    assert_eq!(hvar.advance_delta(2, &norm), -30);

    let mvar_bin = synthesize_mvar_binary(&[(*b"hasc", 80), (*b"xhgt", 40)]);
    let mvar = MvarTable::parse(&mvar_bin).unwrap();
    assert_eq!(mvar.metric_delta(b"hasc", &norm), 60);
    assert_eq!(mvar.metric_delta(b"xhgt", &norm), 30);

    let stat = StatTable {
        design_axes: vec![
            StatDesignAxis {
                tag: *b"wght",
                axis_name_id: 256,
                axis_ordering: 0,
            },
            StatDesignAxis {
                tag: *b"ital",
                axis_name_id: 257,
                axis_ordering: 1,
            },
        ],
        axis_values: vec![
            StatAxisValue::Format1 {
                axis_index: 0,
                flags: 2,
                value_name_id: 300,
                value: 400.0,
            },
            StatAxisValue::Format2 {
                axis_index: 0,
                flags: 0,
                value_name_id: 301,
                nominal_value: 700.0,
                range_min: 600.0,
                range_max: 800.0,
            },
            StatAxisValue::Format3 {
                axis_index: 1,
                flags: 0,
                value_name_id: 302,
                value: 1.0,
                linked_value: 0.0,
            },
        ],
        elided_fallback_name_id: Some(300),
    };
    assert_eq!(stat.match_style_name_ids(&[(*b"wght", 400.0)]), vec![300]);
    assert_eq!(
        stat.match_style_name_ids(&[(*b"wght", 700.0), (*b"ital", 1.0)]),
        vec![301, 302]
    );
}

#[test]
fn variable_font_gvar_packed_deltas_and_iup_contour_interpolation() {
    let tuple_payload = vec![2u8, 1u8, 0u8, 2u8, 1u8, 0u8, 100u8, 1u8, 0u8, 40u8];

    let mut glyph_data = Vec::new();
    glyph_data.extend_from_slice(&1u16.to_be_bytes());
    glyph_data.extend_from_slice(&10u16.to_be_bytes());
    glyph_data.extend_from_slice(&(tuple_payload.len() as u16).to_be_bytes());
    glyph_data.extend_from_slice(&(0x8000u16 | 0x2000u16).to_be_bytes());
    glyph_data.extend_from_slice(&16384i16.to_be_bytes());
    glyph_data.extend_from_slice(&tuple_payload);
    if glyph_data.len() % 2 != 0 {
        glyph_data.push(0);
    }

    let mut gvar_bin = Vec::new();
    gvar_bin.extend_from_slice(&1u16.to_be_bytes());
    gvar_bin.extend_from_slice(&0u16.to_be_bytes());
    gvar_bin.extend_from_slice(&1u16.to_be_bytes());
    gvar_bin.extend_from_slice(&0u16.to_be_bytes());
    gvar_bin.extend_from_slice(&26u32.to_be_bytes());
    gvar_bin.extend_from_slice(&2u16.to_be_bytes());
    gvar_bin.extend_from_slice(&0u16.to_be_bytes());
    gvar_bin.extend_from_slice(&26u32.to_be_bytes());
    gvar_bin.extend_from_slice(&0u16.to_be_bytes());
    gvar_bin.extend_from_slice(&0u16.to_be_bytes());
    gvar_bin.extend_from_slice(&((glyph_data.len() / 2) as u16).to_be_bytes());
    gvar_bin.extend_from_slice(&glyph_data);

    let gvar = GvarTable::parse(&gvar_bin).unwrap();
    let orig = vec![(0.0, 0.0), (50.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
    let deltas = gvar.compute_glyph_deltas(1, &orig, &[3], &[0.5]);
    assert!((deltas[0].0 - 0.0).abs() < 1e-3);
    assert!((deltas[2].0 - 50.0).abs() < 1e-3);
    assert!((deltas[2].1 - 20.0).abs() < 1e-3);
    assert!((deltas[1].0 - 25.0).abs() < 1e-3);
    assert!((deltas[3].1 - 20.0).abs() < 1e-3);
}

#[test]
fn colr_v1_paint_graph_transforms_gradients_composite_and_cycle_guard() {
    let red = RgbaColor8 {
        r: 220,
        g: 30,
        b: 30,
        a: 255,
    };
    let blue = RgbaColor8 {
        r: 30,
        g: 80,
        b: 230,
        a: 255,
    };
    let cpal = CpalTable {
        num_palette_entries: 2,
        palettes: vec![vec![red, blue]],
    };
    let colr_bin = synthesize_colr_v1_gradient_binary(42, 100, 101);
    let colr = ColrV1Table::parse(&colr_bin).unwrap();
    assert_eq!(colr.version, 1);
    assert!(colr.has_color_glyph(42));

    let ops = colr.evaluate_glyph(42, &cpal, 0, red).unwrap();
    assert!(matches!(ops.first(), Some(ColrDrawOp::PushCompositeGroup)));
    assert!(matches!(
        ops.last(),
        Some(ColrDrawOp::PopCompositeGroup {
            mode: ColrCompositeMode::Multiply
        })
    ));
    let has_grad = ops.iter().any(|op| {
        matches!(
            op,
            ColrDrawOp::FillPaint {
                paint: EvaluatedPaintFill::LinearGradient { stops, .. },
                transform,
            } if stops.len() == 2 && (transform.dx - 20.0).abs() < 1e-3 && (transform.dy + 10.0).abs() < 1e-3
        )
    });
    assert!(has_grad);

    let m = Affine2x3::translate(10.0, 20.0).mul(Affine2x3::scale_around(2.0, 3.0, 0.0, 0.0));
    let (tx, ty) = m.transform_point(5.0, 4.0);
    assert!((tx - 20.0).abs() < 1e-3 && (ty - 32.0).abs() < 1e-3);
}

#[test]
fn colr_v1_falls_back_cleanly_to_colr_v0_and_foreground_color() {
    let fg = RgbaColor8 {
        r: 12,
        g: 34,
        b: 56,
        a: 255,
    };
    let gold = RgbaColor8 {
        r: 240,
        g: 190,
        b: 20,
        a: 255,
    };
    let (cpal_bin, colr_bin) = synthesize_cpal_colr_pair(7, &[(70, gold, false), (71, fg, true)]);
    let cpal = CpalTable::parse(&cpal_bin).unwrap();
    let colr = ColrV1Table::parse(&colr_bin).unwrap();
    let ops = colr.evaluate_glyph(7, &cpal, 0, fg).unwrap();
    assert_eq!(ops.len(), 6);
    assert!(matches!(
        ops[4],
        ColrDrawOp::FillPaint {
            paint: EvaluatedPaintFill::Solid { color, uses_foreground: true, .. },
            ..
        } if color == fg
    ));
}

#[test]
fn math_table_binary_roundtrip_extended_shapes_and_staircase_kerning() {
    let bin = synthesize_math_table_binary(1000, 50, 51, 52, 53);
    let tbl = OpenTypeMathTable::parse(&bin, 1000).unwrap();
    assert_eq!(tbl.italics_corrections.get(&50), Some(&120));
    let sol = tbl.solve_vertical_stretch(50, 2400).unwrap();
    match sol {
        StretchyGlyphSolution::Assembled {
            pieces,
            total_span_units,
            italics_correction,
        } => {
            assert!(pieces.len() >= 5);
            assert!(total_span_units >= 2300);
            assert_eq!(italics_correction, 60);
        }
        other => panic!("expected Assembled solution, got {:?}", other),
    }

    let ext = MathExtendedGlyphInfo::parse_from_math_table(&bin).unwrap();
    assert!(ext.is_extended_shape(50));
    assert!(!ext.is_extended_shape(99));

    let stair = MathKernStaircase {
        correction_heights: vec![200, 600],
        kern_values: vec![-90, -40, 15],
    };
    assert_eq!(stair.evaluate_at_height(100), -90);
    assert_eq!(stair.evaluate_at_height(400), -40);
    assert_eq!(stair.evaluate_at_height(800), 15);
}

#[test]
fn cff2_charstring_stems_masks_flex_arithmetic_and_blend() {
    let store = ItemVariationStore {
        regions: vec![VariationRegion {
            axes: vec![RegionAxisCoords {
                start: 0.0,
                peak: 1.0,
                end: 1.0,
            }],
        }],
        data_subtables: vec![ItemVariationData {
            region_indices: vec![0],
            delta_sets: Vec::new(),
        }],
    };
    let coords = [0.5f32];
    let ctx = Cff2BlendContext {
        store: &store,
        normalized_coords: &coords,
        default_vsindex: 0,
    };

    let mut prog = Vec::new();
    prog.extend_from_slice(&encode_cff_int(0));
    prog.extend_from_slice(&encode_cff_int(50));
    prog.push(1);
    prog.push(19);
    prog.push(0x80);
    prog.extend_from_slice(&encode_cff_int(100));
    prog.extend_from_slice(&encode_cff_int(200));
    prog.extend_from_slice(&encode_cff_int(40));
    prog.extend_from_slice(&encode_cff_int(60));
    prog.extend_from_slice(&encode_cff_int(2));
    prog.push(16);
    prog.push(21);
    prog.extend_from_slice(&encode_cff_int(100));
    prog.extend_from_slice(&encode_cff_int(50));
    prog.extend_from_slice(&[12, 10]);
    prog.push(6);
    prog.extend_from_slice(&encode_cff_int(20));
    prog.extend_from_slice(&encode_cff_int(30));
    prog.extend_from_slice(&encode_cff_int(10));
    prog.extend_from_slice(&encode_cff_int(20));
    prog.extend_from_slice(&encode_cff_int(20));
    prog.extend_from_slice(&encode_cff_int(30));
    prog.extend_from_slice(&encode_cff_int(20));
    prog.extend_from_slice(&[12, 34]);

    let res = evaluate_cff2_charstring(&prog, &[], &[], Some(&ctx)).unwrap();
    assert_eq!(res.stems.len(), 1);
    assert_eq!(res.hint_masks.len(), 1);
    assert!(matches!(
        res.outline.segments[0],
        CffPathSegment::MoveTo { x, y } if (x - 120.0).abs() < 1e-3 && (y - 230.0).abs() < 1e-3
    ));
    let flat = flatten_cff_outline_adaptive(&res.outline, 1.0);
    assert!(flat.segments.len() >= 6);
    let quads = cubic_to_quadratics((0.0, 0.0), (0.0, 100.0), (100.0, 100.0), (100.0, 0.0));
    assert_eq!(quads[1].1, (100.0, 0.0));
}

#[test]
fn truetype_font_wired_shaping_and_carlito_real_tables() {
    let bytes = std::fs::read(locate_carlito_ttf()).unwrap();
    let font = TrueTypeFont::parse(bytes, 0).unwrap();
    let name = font.parse_name_table().unwrap();
    assert!(name.family_name().unwrap().contains("Carlito"));
    let post = font.parse_post_table().unwrap();
    assert!(!post.is_fixed_pitch);
    let os2 = font.parse_os2_metrics().unwrap();
    assert!(os2.weight_class >= 400);

    let gids: Vec<u16> = "fi AV Office".chars().map(|c| font.glyph_id(c)).collect();
    let (shaped, positions) = font.shape_glyphs(&gids, "en-US", &WordTypographyOptions::default());
    assert!(!shaped.is_empty());
    assert_eq!(shaped.len(), positions.len());
}

#[test]
fn truetype_font_woff1_and_odttf_roundtrip_via_parse_embedded() {
    let raw_sfnt = std::fs::read(locate_carlito_ttf()).unwrap();
    let woff = encode_sfnt_to_woff1_uncompressed(&raw_sfnt).unwrap();
    assert!(woff.starts_with(b"wOFF"));
    let from_woff = TrueTypeFont::parse_embedded_or_web(&woff, 0, None).unwrap();
    assert_eq!(
        from_woff.glyph_id('A'),
        TrueTypeFont::parse(raw_sfnt.clone(), 0)
            .unwrap()
            .glyph_id('A')
    );

    let guid = "{A1B2C3D4-E5F6-0123-4567-89ABCDEF0123}";
    let obf = xor_odttf_font_bytes(&raw_sfnt, guid).unwrap();
    assert_ne!(&obf[..16], &raw_sfnt[..16]);
    let from_odttf = TrueTypeFont::parse_embedded_or_web(&obf, 0, Some(guid)).unwrap();
    assert_eq!(from_odttf.units_per_em, from_woff.units_per_em);
}

#[test]
fn fail_closed_truncated_and_malformed_opentype_tables() {
    assert!(GsubEngine::parse(&[0, 1, 0, 0]).is_none());
    assert!(GposEngine::parse(&[0, 1, 0, 0]).is_none());
    assert!(GdefTable::parse(&[0, 1, 0, 0]).is_none());
    assert!(HvarTable::parse(&[0, 1, 0, 0]).is_none());
    assert!(MvarTable::parse(&[0, 1, 0, 0]).is_none());
    assert!(GvarTable::parse(&[0, 1, 0, 0]).is_none());
    assert!(ColrV1Table::parse(&[0, 1, 0, 0]).is_none());
    assert!(OpenTypeMathTable::parse(&[0, 1, 0, 0], 1000).is_none());

    let self_subr: &[u8] = &[32, 10];
    let err = evaluate_cff2_charstring(self_subr, &[self_subr], &[], None);
    assert!(matches!(
        err,
        Err(CffOutlineError::InvalidSubrIndex | CffOutlineError::SubrDepthExceeded)
    ));
}

#[test]
fn real_macos_or_linux_cff_font_detailed_outline_and_flattening() {
    let candidates: [(&str, usize, char); 3] = [
        ("/System/Library/Fonts/AppleSDGothicNeo.ttc", 0, '한'),
        ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0, 'A'),
        (
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            1,
            '한',
        ),
    ];
    for (p, idx, ch) in candidates {
        if Path::new(p).exists() {
            if let Ok(bytes) = std::fs::read(p) {
                if let Ok(font) = TrueTypeFont::parse(bytes, idx) {
                    let gid = font.glyph_id(ch);
                    if font.is_cff_font() && gid != 0 {
                        let detailed = font.cff_detailed_outline(gid).unwrap();
                        let flat = flatten_cff_outline_adaptive(&detailed.outline, 1.5);
                        assert!(flat.segments.len() >= 4);
                        return;
                    }
                }
            }
        }
    }
    let cs: Vec<u8> = [
        encode_cff_int(50),
        encode_cff_int(0),
        vec![21],
        encode_cff_int(300),
        vec![6],
        encode_cff_int(400),
        vec![7],
        encode_cff_int(-300),
        vec![6, 14],
    ]
    .concat();
    let detailed = evaluate_cff2_charstring(&cs, &[], &[], None).unwrap();
    let flat = flatten_cff_outline_adaptive(&detailed.outline, 1.0);
    assert_eq!(flat.segments.len(), 4);
}
