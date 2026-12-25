// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use docx4_omml::math_constants::{
    encode_math_constants_subtable, synthesize_math_table_bytes, MathGlyphKernRecord,
    MathKernCorner, MathKernStaircase,
};
use docx4_omml::{
    format_omml_to_latex, format_omml_to_mathml, format_omml_to_unicodemath, layout_math_expr,
    layout_math_expr_with_constants, layout_math_expr_wrapped, parse_omath_expr,
    serialize_omath_expr_xml_string, BorderBoxProps, BreakBinaryPlacement, DefaultMathOracle,
    FractionKind, GroupChrProps, MathAtomRole, MathConstantsProfile, MathExpr,
    MathLineBreakOptions, MathNode, MathPrimitive, MathRun, OpenTypeMathTable, PhantomProps,
};
use docx4_units::{HalfPt, PointTwip, Twip};
use docx4_xml::{parse_xml_str, XmlLimits};

fn parse_expr(xml: &str) -> MathExpr {
    let doc = parse_xml_str(xml, &XmlLimits::default()).expect("parse OMML XML");
    parse_omath_expr(&doc.root).expect("parse m:oMath")
}

#[test]
fn inline_euler_identity_superscript_optical_shift_and_spacing() {
    let xml = r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
      <m:sSup>
        <m:e><m:r><m:t>e</m:t></m:r></m:e>
        <m:sup><m:r><m:t>iπ</m:t></m:r></m:sup>
      </m:sSup>
      <m:r><m:t>+1=0</m:t></m:r>
    </m:oMath>"#;
    let expr = parse_expr(xml);
    let hps = HalfPt(22);
    let em = hps.to_twip().0;
    let laid = layout_math_expr(
        &expr,
        false,
        hps,
        "Cambria Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );

    let mut e_y = None;
    let mut i_y = None;
    let mut pi_right = None;
    let mut plus_x = None;
    for p in &laid.primitives {
        if let MathPrimitive::Glyph {
            ch,
            x,
            baseline_y,
            advance,
            ..
        } = p
        {
            match *ch {
                'e' => e_y = Some(baseline_y.0),
                'i' => i_y = Some(baseline_y.0),
                'π' => pi_right = Some(x.0 + advance.0),
                '+' => plus_x = Some(x.0),
                _ => {}
            }
        }
    }
    let shift_up = e_y.expect("glyph e") - i_y.expect("glyph i");
    assert!(
        shift_up >= (em * 33) / 100 && shift_up <= (em * 39) / 100,
        "expected optical x-height sup_shift_up in 0.33..0.39em ({}..{}), got {}",
        (em * 33) / 100,
        (em * 39) / 100,
        shift_up
    );
    let gap_before_plus = plus_x.expect("glyph +") - pi_right.expect("glyph π");
    assert!(
        gap_before_plus >= (em * 8) / 100,
        "expected clean pad_after before '+' (>= {}), got {}",
        (em * 8) / 100,
        gap_before_plus
    );

    let cap_expr = parse_expr(
        r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
          <m:sSup><m:e><m:r><m:t>A</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup>
        </m:oMath>"#,
    );
    let frac_expr = parse_expr(
        r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
          <m:sSup>
            <m:e><m:d><m:e><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>b</m:t></m:r></m:den></m:f></m:e></m:d></m:e>
            <m:sup><m:r><m:t>2</m:t></m:r></m:sup>
          </m:sSup>
        </m:oMath>"#,
    );
    let cap_laid = layout_math_expr(
        &cap_expr,
        false,
        hps,
        "Cambria Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );
    let frac_laid = layout_math_expr(
        &frac_expr,
        true,
        hps,
        "Cambria Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );
    let cap_sup_y = cap_laid
        .primitives
        .iter()
        .find_map(|p| match p {
            MathPrimitive::Glyph {
                ch: '2',
                baseline_y,
                ..
            } => Some(-baseline_y.0),
            _ => None,
        })
        .expect("cap sup");
    let frac_sup_y = frac_laid
        .primitives
        .iter()
        .find_map(|p| match p {
            MathPrimitive::Glyph {
                ch: '2',
                baseline_y,
                ..
            } => Some(-baseline_y.0),
            _ => None,
        })
        .expect("frac sup");
    assert!(
        shift_up < cap_sup_y,
        "lowercase e shift ({shift_up}) should be below cap A ({cap_sup_y})"
    );
    assert!(
        cap_sup_y < frac_sup_y,
        "cap A shift ({cap_sup_y}) should be below tall fraction ({frac_sup_y})"
    );
}

#[test]
fn opentype_math_table_binary_roundtrip_and_profiles() {
    let cambria = MathConstantsProfile::for_font_family("Cambria Math");
    let lm = MathConstantsProfile::for_font_family("Latin Modern Math");
    let stix = MathConstantsProfile::for_font_family("STIX Two Math");
    assert_eq!(cambria.script_percent_scale_down, 73);
    assert_eq!(lm.script_percent_scale_down, 70);
    assert_eq!(stix.script_percent_scale_down, 71);

    let subtable = encode_math_constants_subtable(&stix);
    assert_eq!(subtable.len(), 214);

    let bin = synthesize_math_table_bytes(&lm, &[(42, 135), (7, 45)], &[(42, 310)]);
    let parsed = OpenTypeMathTable::parse(&bin, 1000).expect("parse synthesized MATH table");
    assert_eq!(parsed.constants.axis_height, lm.axis_height);
    assert_eq!(
        parsed.constants.fraction_rule_thickness,
        lm.fraction_rule_thickness
    );
    assert_eq!(
        parsed.constants.radical_degree_bottom_raise_percent,
        lm.radical_degree_bottom_raise_percent
    );
    assert_eq!(parsed.italics_correction_for_gid(42), Some(135));
    assert_eq!(parsed.italics_correction_for_gid(7), Some(45));
    assert_eq!(parsed.top_accent_attachment_for_gid(42), Some(310));
    assert_eq!(parsed.top_accent_attachment_for_gid(999), None);

    let rec = MathGlyphKernRecord {
        glyph_id: 10,
        top_right: Some(MathKernStaircase {
            correction_heights: vec![200, 500],
            kern_values: vec![-40, -15, 25],
        }),
        ..MathGlyphKernRecord::default()
    };
    assert_eq!(rec.kern(MathKernCorner::TopRight, 100), -40);
    assert_eq!(rec.kern(MathKernCorner::TopRight, 350), -15);
    assert_eq!(rec.kern(MathKernCorner::TopRight, 650), 25);

    assert!(OpenTypeMathTable::parse(&[0, 2, 0, 0, 0, 0, 0, 0, 0, 0], 1000).is_none());
    assert!(OpenTypeMathTable::parse(&[0, 1, 0], 1000).is_none());
}

#[test]
fn fraction_variants_bar_nobar_skewed_linear_and_nesting() {
    let bar_expr = parse_expr(
        r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
          <m:f><m:num><m:r><m:t>1</m:t></m:r></m:num><m:den>
            <m:r><m:t>1+</m:t></m:r>
            <m:f><m:num><m:r><m:t>1</m:t></m:r></m:num><m:den><m:r><m:t>x</m:t></m:r></m:den></m:f>
          </m:den></m:f>
        </m:oMath>"#,
    );
    let bar_laid = layout_math_expr(
        &bar_expr,
        true,
        HalfPt(24),
        "Cambria Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );
    let rule_count = bar_laid
        .primitives
        .iter()
        .filter(|p| matches!(p, MathPrimitive::RuleRect { .. }))
        .count();
    assert_eq!(
        rule_count, 2,
        "continued fraction must emit 2 horizontal fraction bars"
    );

    for (kind, expect_rules, expect_polylines) in [
        (FractionKind::NoBar, 0usize, 0usize),
        (FractionKind::Skewed, 0usize, 1usize),
        (FractionKind::Linear, 0usize, 1usize),
    ] {
        let e = MathExpr {
            nodes: vec![MathNode::Fraction {
                kind,
                num: vec![MathNode::Run(MathRun {
                    text: "n".to_string(),
                    ..MathRun::default()
                })],
                den: vec![MathNode::Run(MathRun {
                    text: "k".to_string(),
                    ..MathRun::default()
                })],
            }],
        };
        let laid = layout_math_expr(
            &e,
            true,
            HalfPt(22),
            "Cambria Math",
            "Noto Sans CJK KR",
            "000000",
            &DefaultMathOracle,
        );
        let rules = laid
            .primitives
            .iter()
            .filter(|p| matches!(p, MathPrimitive::RuleRect { .. }))
            .count();
        let polys = laid
            .primitives
            .iter()
            .filter(|p| matches!(p, MathPrimitive::Polyline { .. }))
            .count();
        assert_eq!(rules, expect_rules, "unexpected rule count for {kind:?}");
        assert_eq!(
            polys, expect_polylines,
            "unexpected polyline count for {kind:?}"
        );
    }
}

#[test]
fn radical_with_degree_kerning_and_tall_radicand() {
    let xml = r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
      <m:rad>
        <m:radPr><m:degHide m:val="0"/></m:radPr>
        <m:deg><m:r><m:t>3</m:t></m:r></m:deg>
        <m:e><m:f><m:num><m:r><m:t>x</m:t></m:r></m:num><m:den><m:r><m:t>y</m:t></m:r></m:den></m:f></m:e>
      </m:rad>
    </m:oMath>"#;
    let expr = parse_expr(xml);
    let laid = layout_math_expr(
        &expr,
        true,
        HalfPt(24),
        "Latin Modern Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );

    let deg_atom = laid
        .hit_atoms
        .iter()
        .find(|a| a.role == MathAtomRole::Degree)
        .expect("degree atom");
    let rad_atom = laid
        .hit_atoms
        .iter()
        .find(|a| a.role == MathAtomRole::Radicand)
        .expect("radicand atom");
    assert!(
        deg_atom.bounds.max_x.0 <= rad_atom.bounds.min_x.0,
        "degree must sit left of radicand"
    );
    assert!(
        laid.ascent.0 > 350,
        "tall fraction radical must stretch vertically"
    );
}

#[test]
fn stretched_delimiters_cover_brackets_norms_floor_ceil_and_separators() {
    for (beg, end, sep) in [
        (Some('('), Some(')'), '|'),
        (Some('['), Some(']'), '|'),
        (Some('{'), Some('}'), '|'),
        (Some('⟨'), Some('⟩'), '|'),
        (Some('‖'), Some('‖'), '|'),
        (Some('⌊'), Some('⌋'), '|'),
        (Some('⌈'), Some('⌉'), '|'),
        (Some('⟦'), Some('⟧'), '|'),
    ] {
        let e = MathExpr {
            nodes: vec![MathNode::Delimiter {
                beg_chr: beg,
                end_chr: end,
                sep_chr: sep,
                elements: vec![
                    vec![MathNode::Run(MathRun {
                        text: "ψ".to_string(),
                        ..MathRun::default()
                    })],
                    vec![MathNode::Fraction {
                        kind: FractionKind::Bar,
                        num: vec![MathNode::Run(MathRun {
                            text: "H".to_string(),
                            ..MathRun::default()
                        })],
                        den: vec![MathNode::Run(MathRun {
                            text: "2".to_string(),
                            ..MathRun::default()
                        })],
                    }],
                ],
            }],
        };
        let laid = layout_math_expr(
            &e,
            true,
            HalfPt(22),
            "Cambria Math",
            "Noto Sans CJK KR",
            "000000",
            &DefaultMathOracle,
        );
        assert!(
            laid.total_height().0 > 420,
            "delimiter {:?}..{:?} must stretch over fraction",
            beg,
            end
        );
        let body_atoms = laid
            .hit_atoms
            .iter()
            .filter(|a| a.role == MathAtomRole::DelimiterBody)
            .count();
        assert!(body_atoms >= 2, "expected at least 2 delimiter body atoms");
    }
}

#[test]
fn wide_stretchy_accents_and_over_under_bars() {
    let wide_base = vec![MathNode::Run(MathRun {
        text: "xyz".to_string(),
        ..MathRun::default()
    })];
    let narrow_base = vec![MathNode::Run(MathRun {
        text: "x".to_string(),
        ..MathRun::default()
    })];
    for ch in [
        '^', '~', '→', '←', '↔', '⇀', '↽', '\u{0307}', '\u{0308}', '\u{20DB}', '\u{030C}',
        '\u{0306}',
    ] {
        let wide_laid = layout_math_expr(
            &MathExpr {
                nodes: vec![MathNode::Accent {
                    chr: ch,
                    base: wide_base.clone(),
                }],
            },
            false,
            HalfPt(22),
            "Cambria Math",
            "Noto Sans CJK KR",
            "000000",
            &DefaultMathOracle,
        );
        let narrow_laid = layout_math_expr(
            &MathExpr {
                nodes: vec![MathNode::Accent {
                    chr: ch,
                    base: narrow_base.clone(),
                }],
            },
            false,
            HalfPt(22),
            "Cambria Math",
            "Noto Sans CJK KR",
            "000000",
            &DefaultMathOracle,
        );
        assert!(
            wide_laid.width.0 > narrow_laid.width.0,
            "accent {ch:?} must accommodate wide base"
        );
        assert!(
            wide_laid.primitives.len() > 3,
            "accent {ch:?} must emit vector geometry"
        );
    }

    let over = layout_math_expr(
        &MathExpr {
            nodes: vec![MathNode::Bar {
                pos_top: true,
                base: wide_base.clone(),
            }],
        },
        false,
        HalfPt(22),
        "Cambria Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );
    let under = layout_math_expr(
        &MathExpr {
            nodes: vec![MathNode::Bar {
                pos_top: false,
                base: wide_base,
            }],
        },
        false,
        HalfPt(22),
        "Cambria Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );
    assert!(over.ascent.0 > under.ascent.0, "overbar must expand ascent");
    assert!(
        under.descent.0 > over.descent.0,
        "underbar must expand descent"
    );
}

#[test]
fn nary_operators_underover_vs_subsup_and_extended_symbols() {
    for chr in [
        '∑', '∏', '∐', '∫', '∬', '∭', '∮', '⋃', '⋂', '⋁', '⋀', '⨁', '⨂',
    ] {
        let xml = format!(
            r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
              <m:nary>
                <m:naryPr><m:chr m:val="{chr}"/></m:naryPr>
                <m:sub><m:r><m:t>0</m:t></m:r></m:sub>
                <m:sup><m:r><m:t>∞</m:t></m:r></m:sup>
                <m:e><m:r><m:t>f(x)</m:t></m:r></m:e>
              </m:nary>
            </m:oMath>"#
        );
        let expr = parse_expr(&xml);
        let laid = layout_math_expr(
            &expr,
            true,
            HalfPt(22),
            "Cambria Math",
            "Noto Sans CJK KR",
            "000000",
            &DefaultMathOracle,
        );
        assert!(
            laid.width.0 > 400 && laid.total_height().0 > 400,
            "nary {chr} must render non-trivial box"
        );
        let lo = laid
            .hit_atoms
            .iter()
            .find(|a| a.role == MathAtomRole::LimitLower)
            .expect("lower limit");
        let hi = laid
            .hit_atoms
            .iter()
            .find(|a| a.role == MathAtomRole::LimitUpper)
            .expect("upper limit");
        assert!(
            hi.bounds.min_y.0 < lo.bounds.min_y.0,
            "upper limit must be above lower limit for {chr}"
        );
    }
}

#[test]
fn matrix_column_alignment_left_center_right_and_spacing_rules() {
    let xml = r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
      <m:m>
        <m:mPr>
          <m:baseJc m:val="center"/>
          <m:rSpRule m:val="2"/>
          <m:mcs>
            <m:mc><m:mcPr><m:count m:val="1"/><m:mcJc m:val="left"/></m:mcPr></m:mc>
            <m:mc><m:mcPr><m:count m:val="1"/><m:mcJc m:val="center"/></m:mcPr></m:mc>
            <m:mc><m:mcPr><m:count m:val="1"/><m:mcJc m:val="right"/></m:mcPr></m:mc>
          </m:mcs>
        </m:mPr>
        <m:mr>
          <m:e><m:r><m:t>1</m:t></m:r></m:e>
          <m:e><m:r><m:t>2</m:t></m:r></m:e>
          <m:e><m:r><m:t>3</m:t></m:r></m:e>
        </m:mr>
        <m:mr>
          <m:e><m:r><m:t>12345</m:t></m:r></m:e>
          <m:e><m:r><m:t>23456</m:t></m:r></m:e>
          <m:e><m:r><m:t>34567</m:t></m:r></m:e>
        </m:mr>
      </m:m>
    </m:oMath>"#;
    let expr = parse_expr(xml);
    let laid = layout_math_expr(
        &expr,
        true,
        HalfPt(22),
        "Cambria Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );

    let find_cell = |txt: &str| {
        laid.hit_atoms
            .iter()
            .find(|a| a.role == MathAtomRole::MatrixCell && a.text_preview == txt)
            .unwrap_or_else(|| panic!("missing cell {txt}"))
    };
    let c0_narrow = find_cell("1");
    let c0_wide = find_cell("12345");
    let c1_narrow = find_cell("2");
    let c1_wide = find_cell("23456");
    let c2_narrow = find_cell("3");
    let c2_wide = find_cell("34567");

    assert_eq!(
        c0_narrow.bounds.min_x, c0_wide.bounds.min_x,
        "col 0 must be left-aligned"
    );
    assert!(
        c1_narrow.bounds.min_x.0 > c1_wide.bounds.min_x.0,
        "col 1 must be centered"
    );
    assert_eq!(
        c2_narrow.bounds.max_x, c2_wide.bounds.max_x,
        "col 2 must be right-aligned"
    );
}

#[test]
fn equation_array_ampersand_alignment_and_equation_numbering() {
    let xml = r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
      <m:eqArr>
        <m:eqArrPr><m:rSpRule m:val="1"/></m:eqArrPr>
        <m:e><m:r><m:t>a+b+c&amp;=d#(1)</m:t></m:r></m:e>
        <m:e><m:r><m:t>x&amp;=y+z#(2)</m:t></m:r></m:e>
      </m:eqArr>
    </m:oMath>"#;
    let expr = parse_expr(xml);
    let laid = layout_math_expr(
        &expr,
        true,
        HalfPt(22),
        "Cambria Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );

    let eq_xs: Vec<i32> = laid
        .primitives
        .iter()
        .filter_map(|p| match p {
            MathPrimitive::Glyph { ch: '=', x, .. } => Some(x.0),
            _ => None,
        })
        .collect();
    assert_eq!(eq_xs.len(), 2, "expected 2 aligned '=' glyphs");
    assert!(
        (eq_xs[0] - eq_xs[1]).abs() <= 2,
        "'=' columns must align vertically: got {:?}",
        eq_xs
    );

    let num_xs: Vec<i32> = laid
        .primitives
        .iter()
        .filter_map(|p| match p {
            MathPrimitive::Glyph {
                ch: '1' | '2', x, ..
            } => Some(x.0),
            _ => None,
        })
        .collect();
    assert_eq!(num_xs.len(), 2);
    assert!(
        (num_xs[0] - num_xs[1]).abs() <= 2,
        "equation numbers must align on the right"
    );
    assert!(
        num_xs[0] > eq_xs[0] + 200,
        "equation numbers must sit to the right of RHS"
    );
}

#[test]
fn phantom_visibility_and_zero_dimension_flags() {
    let xml_hidden = r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
      <m:phant>
        <m:phantPr><m:show m:val="0"/></m:phantPr>
        <m:e><m:r><m:t>abc</m:t></m:r></m:e>
      </m:phant>
    </m:oMath>"#;
    let hidden = layout_math_expr(
        &parse_expr(xml_hidden),
        false,
        HalfPt(22),
        "Cambria Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );
    assert!(
        hidden.primitives.is_empty(),
        "hidden phantom must emit zero primitives"
    );
    assert!(
        hidden.width.0 > 200,
        "hidden phantom must retain width when zeroWid=0"
    );

    let zero_wid_expr = MathExpr {
        nodes: vec![MathNode::Phantom {
            props: PhantomProps {
                show: false,
                zero_wid: true,
                zero_asc: true,
                zero_desc: true,
                transp: false,
            },
            body: vec![MathNode::Run(MathRun {
                text: "abcdef".to_string(),
                ..MathRun::default()
            })],
        }],
    };
    let zw = layout_math_expr(
        &zero_wid_expr,
        false,
        HalfPt(22),
        "Cambria Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );
    assert!(
        zw.width.0 < hidden.width.0,
        "zeroWid phantom must collapse width"
    );
}

#[test]
fn border_box_edges_and_diagonal_strikethroughs() {
    let xml = r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
      <m:borderBox>
        <m:borderBoxPr>
          <m:hideTop m:val="1"/>
          <m:hideRight m:val="1"/>
          <m:strikeH m:val="1"/>
          <m:strikeV m:val="1"/>
          <m:strikeBLTR m:val="1"/>
          <m:strikeTLBR m:val="1"/>
        </m:borderBoxPr>
        <m:e><m:r><m:t>E=mc</m:t></m:r></m:e>
      </m:borderBox>
    </m:oMath>"#;
    let laid = layout_math_expr(
        &parse_expr(xml),
        true,
        HalfPt(22),
        "Cambria Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );
    let rules = laid
        .primitives
        .iter()
        .filter(|p| matches!(p, MathPrimitive::RuleRect { .. }))
        .count();
    let diags = laid
        .primitives
        .iter()
        .filter(|p| matches!(p, MathPrimitive::Polyline { .. }))
        .count();
    assert_eq!(
        rules, 4,
        "2 visible borders (bot+left) + strikeH + strikeV = 4 RuleRects"
    );
    assert_eq!(diags, 2, "strikeBLTR + strikeTLBR = 2 diagonal Polylines");
}

#[test]
fn group_chr_overbrace_underbrace_and_limit_stacks() {
    let xml = r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
      <m:groupChr>
        <m:groupChrPr><m:chr m:val="⏞"/><m:pos m:val="top"/></m:groupChrPr>
        <m:e><m:r><m:t>a+b+c</m:t></m:r></m:e>
      </m:groupChr>
      <m:r><m:t>+</m:t></m:r>
      <m:limLow>
        <m:e><m:r><m:t>lim</m:t></m:r></m:e>
        <m:lim><m:r><m:t>x→0</m:t></m:r></m:lim>
      </m:limLow>
      <m:limUpp>
        <m:e><m:r><m:t>=</m:t></m:r></m:e>
        <m:lim><m:r><m:t>def</m:t></m:r></m:lim>
      </m:limUpp>
    </m:oMath>"#;
    let laid = layout_math_expr(
        &parse_expr(xml),
        true,
        HalfPt(22),
        "Cambria Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
    );
    assert!(
        laid.primitives
            .iter()
            .any(|p| matches!(p, MathPrimitive::Polyline { .. })),
        "expected overbrace polyline"
    );
    assert!(laid
        .hit_atoms
        .iter()
        .any(|a| a.role == MathAtomRole::LimitLower));
    assert!(laid
        .hit_atoms
        .iter()
        .any(|a| a.role == MathAtomRole::LimitUpper));
}

#[test]
fn multiline_equation_wrapping_dp_and_break_bin_modes() {
    let xml = r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
      <m:r><m:t>y=a+b+c+d+e+f+g+h+k+m+n+p+q+r</m:t></m:r>
    </m:oMath>"#;
    let expr = parse_expr(xml);
    let profile = MathConstantsProfile::cambria_math();

    for mode in [
        BreakBinaryPlacement::Before,
        BreakBinaryPlacement::After,
        BreakBinaryPlacement::Repeat,
    ] {
        let opts = MathLineBreakOptions {
            max_width: Twip(1500),
            break_bin: mode,
            continuation_indent: Twip(300),
            align_to_first_relation: true,
            line_gap_twip: Twip(120),
            max_lines: 16,
        };
        let wrapped = layout_math_expr_wrapped(
            &expr,
            true,
            HalfPt(22),
            "Cambria Math",
            "Noto Sans CJK KR",
            "000000",
            &DefaultMathOracle,
            &profile,
            &opts,
        );
        assert!(
            wrapped.did_wrap,
            "expected long equation to wrap for {mode:?}"
        );
        assert!(wrapped.lines.len() >= 2);
        assert!(
            wrapped.lines[1].indent_x.0 > 0,
            "continuation line should indent to '='"
        );
        assert!(wrapped.merged.total_height().0 > wrapped.lines[0].layout.total_height().0);

        let last_line = wrapped.lines.last().expect("last wrapped line");
        let probe_y = wrapped.merged.domain_bounds.max_y.0 - last_line.layout.descent.0 / 2 - 20;
        let probe_x = last_line.indent_x.0 + 40;
        assert!(
            wrapped
                .merged
                .hit_test_local(PointTwip::new(probe_x, probe_y))
                .is_some(),
            "hit testing must resolve on wrapped continuation line"
        );
    }
}

#[test]
fn serializers_and_bridges_handle_all_extended_omml_nodes() {
    let expr = MathExpr {
        nodes: vec![
            MathNode::BorderBox {
                props: BorderBoxProps {
                    strike_bltr: true,
                    ..BorderBoxProps::default()
                },
                body: vec![MathNode::Run(MathRun {
                    text: "x".to_string(),
                    ..MathRun::default()
                })],
            },
            MathNode::GroupChr {
                props: GroupChrProps {
                    chr: '⏟',
                    pos_top: false,
                    vert_jc_top: true,
                },
                base: vec![MathNode::Run(MathRun {
                    text: "a+b".to_string(),
                    ..MathRun::default()
                })],
            },
            MathNode::Phantom {
                props: PhantomProps {
                    show: false,
                    zero_wid: true,
                    ..PhantomProps::default()
                },
                body: vec![MathNode::Run(MathRun {
                    text: "z".to_string(),
                    ..MathRun::default()
                })],
            },
            MathNode::LimitLower {
                base: vec![MathNode::Run(MathRun {
                    text: "lim".to_string(),
                    ..MathRun::default()
                })],
                lim: vec![MathNode::Run(MathRun {
                    text: "n→∞".to_string(),
                    ..MathRun::default()
                })],
            },
        ],
    };
    let xml_out = serialize_omath_expr_xml_string(&expr);
    let reparsed = parse_expr(&xml_out);
    assert_eq!(reparsed.nodes.len(), 4);

    let latex = format_omml_to_latex(&expr);
    assert!(
        latex.contains("\\boxed") && latex.contains("\\underbrace") && latex.contains("\\phantom")
    );
    let mathml = format_omml_to_mathml(&expr, true);
    assert!(mathml.contains("menclose") && mathml.contains("mphantom"));
    let um = format_omml_to_unicodemath(&expr);
    assert!(um.contains("\\rect") && um.contains("\\phantom"));
}

#[test]
fn presubsuperscript_and_function_apply_spacing() {
    let xml = r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
      <m:sPre>
        <m:sub><m:r><m:t>92</m:t></m:r></m:sub>
        <m:sup><m:r><m:t>235</m:t></m:r></m:sup>
        <m:e><m:r><m:rPr><m:sty m:val="p"/></m:rPr><m:t>U</m:t></m:r></m:e>
      </m:sPre>
      <m:func>
        <m:fName><m:r><m:t>sin</m:t></m:r></m:fName>
        <m:e><m:r><m:t>θ</m:t></m:r></m:e>
      </m:func>
    </m:oMath>"#;
    let profile = MathConstantsProfile::stix_two_math();
    let laid = layout_math_expr_with_constants(
        &parse_expr(xml),
        true,
        HalfPt(22),
        "STIX Two Math",
        "Noto Sans CJK KR",
        "000000",
        &DefaultMathOracle,
        &profile,
    );
    let u_x = laid
        .primitives
        .iter()
        .find_map(|p| match p {
            MathPrimitive::Glyph { ch: 'U', x, .. } => Some(x.0),
            _ => None,
        })
        .expect("glyph U");
    let sup2_x = laid
        .primitives
        .iter()
        .find_map(|p| match p {
            MathPrimitive::Glyph { ch: '2', x, .. } => Some(x.0),
            _ => None,
        })
        .expect("pre-sup 2");
    assert!(sup2_x < u_x, "pre-superscript must precede base U");

    let s_italic = laid
        .primitives
        .iter()
        .find_map(|p| match p {
            MathPrimitive::Glyph {
                ch: 's', italic, ..
            } => Some(*italic),
            _ => None,
        })
        .expect("glyph s in sin");
    assert!(
        !s_italic,
        "known upright function 'sin' must not be italicized"
    );
}
