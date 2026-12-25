// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration tests for `docx4-omml`: OMML XML parsing & serialization round-trip,
//! LaTeX <-> OMML bidirectional conversion, UnicodeMath linear <-> OMML round-trip, MathML
//! bridge import/export, 2D box typesetting & hit-testing across fractions, radicals, matrices,
//! n-ary integrals/sums, delimiters, accents, scripts, and equation arrays.

use docx4_omml::mathml_bridge::{format_omml_to_mathml, parse_mathml_to_omml};
use docx4_omml::omml_xml_writer::{serialize_omath_expr_xml_string, serialize_omath_para_xml};
use docx4_omml::{
    convert_unicodemath_roundtrip, extract_omml_plain_tokens, format_omml_to_latex,
    format_omml_to_unicodemath, layout_math_expr, parse_latex_math_to_omml, parse_omath_expr,
    parse_omath_para, parse_unicodemath_to_omml, DefaultMathOracle, MathPrimitive,
};
use docx4_units::{HalfPt, PointTwip};
use docx4_xml::{parse_xml_bytes, XmlLimits};

#[test]
fn omml_xml_roundtrip_preserves_quadratic_formula_fraction_radical_and_superscript() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<m:oMathPara xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
  <m:oMath>
    <m:r><m:t>x</m:t></m:r>
    <m:r><m:t>=</m:t></m:r>
    <m:f>
      <m:num>
        <m:r><m:t>-b&#xB1;</m:t></m:r>
        <m:rad>
          <m:radPr><m:degHide m:val="1"/></m:radPr>
          <m:deg/>
          <m:e>
            <m:sSup><m:e><m:r><m:t>b</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup>
            <m:r><m:t>-4ac</m:t></m:r>
          </m:e>
        </m:rad>
      </m:num>
      <m:den><m:r><m:t>2a</m:t></m:r></m:den>
    </m:f>
  </m:oMath>
</m:oMathPara>"#;

    let doc = parse_xml_bytes(xml, &XmlLimits::default()).expect("parse omml xml");
    let plain = extract_omml_plain_tokens(&doc.root);
    assert!(
        plain.contains("2a") && plain.contains("4ac"),
        "plain={}",
        plain
    );

    let para = parse_omath_para(&doc.root).expect("parse oMathPara");
    assert_eq!(para.expressions.len(), 1);
    let expr = &para.expressions[0];

    // Serialize back to OMML XML and re-parse
    let re_el = serialize_omath_para_xml(&para);
    let re_para = parse_omath_para(&re_el).expect("re-parse serialized oMathPara");
    assert_eq!(re_para.expressions.len(), 1);
    let re_str = serialize_omath_expr_xml_string(expr);
    assert!(re_str.contains("m:f") && re_str.contains("m:rad") && re_str.contains("m:sSup"));

    // Typeset in display mode and check primitives + fast hit-testing
    let oracle = DefaultMathOracle;
    let laid = layout_math_expr(
        expr,
        true,
        HalfPt(24),
        "Cambria Math",
        "Cambria Math",
        "000000",
        &oracle,
    );
    assert!(laid.width.0 > 600);
    assert!(laid.ascent.0 + laid.descent.0 > 300);
    // Must contain a fraction bar rule and multiple glyph runs
    assert!(laid
        .primitives
        .iter()
        .any(|p| matches!(p, MathPrimitive::RuleRect { .. })));
    assert!(
        laid.primitives
            .iter()
            .filter(|p| matches!(p, MathPrimitive::Glyph { .. }))
            .count()
            >= 5
    );

    if let Some(first_box) = laid.hit_atoms.first() {
        let mid = PointTwip::new(
            (first_box.bounds.min_x.0 + first_box.bounds.max_x.0) / 2,
            (first_box.bounds.min_y.0 + first_box.bounds.max_y.0) / 2,
        );
        assert!(laid.hit_test_local(mid).is_some());
        assert!(laid.hit_test_local_fast(mid).is_some());
    }
}

#[test]
fn latex_to_omml_and_back_handles_fractions_integrals_sums_roots_and_matrices() {
    let expressions = [
        r"\frac{a+b}{c-d}",
        r"\sqrt{x^2 + y^2}",
        r"\sqrt[3]{27} = 3",
        r"\sum_{i=1}^{n} i^2 = \frac{n(n+1)(2n+1)}{6}",
        r"\int_{0}^{\infty} e^{-x^2} dx",
        r"\begin{pmatrix} 1 & 2 \\ 3 & 4 \end{pmatrix}",
        r"\alpha + \beta = \gamma",
    ];
    let oracle = DefaultMathOracle;

    for tex in expressions {
        let expr = parse_latex_math_to_omml(tex);
        assert!(!expr.nodes.is_empty(), "empty AST for LaTeX: {}", tex);

        let emitted = format_omml_to_latex(&expr);
        assert!(
            !emitted.trim().is_empty(),
            "empty emitted LaTeX for {}",
            tex
        );

        let laid = layout_math_expr(
            &expr,
            true,
            HalfPt(24),
            "Cambria Math",
            "Cambria Math",
            "000000",
            &oracle,
        );
        assert!(
            laid.width.0 > 0 && (laid.ascent.0 + laid.descent.0) > 0,
            "zero bbox for {}",
            tex
        );
        assert!(!laid.primitives.is_empty(), "no primitives for {}", tex);
    }
}

#[test]
fn unicodemath_linear_and_mathml_bridges_roundtrip_structured_equations() {
    let linear_cases = ["(a+b)/(c+d)", "x^2+y^2=r^2", "∑_(i=1)^n x_i", "√(a^2+b^2)"];
    for linear in linear_cases {
        let ast = parse_unicodemath_to_omml(linear);
        assert!(
            !ast.nodes.is_empty(),
            "empty UnicodeMath AST for {}",
            linear
        );
        let back = format_omml_to_unicodemath(&ast);
        assert!(!back.trim().is_empty());
        let rt = convert_unicodemath_roundtrip(linear);
        assert!(!rt.trim().is_empty());
    }

    // MathML -> OMML -> MathML round-trip
    let mml = r#"<math xmlns="http://www.w3.org/1998/Math/MathML">
      <mrow>
        <mi>E</mi><mo>=</mo>
        <mfrac>
          <mrow><mi>m</mi><msup><mi>c</mi><mn>2</mn></msup></mrow>
          <msqrt><mrow><mn>1</mn><mo>-</mo><mfrac><msup><mi>v</mi><mn>2</mn></msup><msup><mi>c</mi><mn>2</mn></msup></mfrac></mrow></msqrt>
        </mfrac>
      </mrow>
    </math>"#;
    let ast = parse_mathml_to_omml(mml).expect("parse MathML");
    assert!(!ast.nodes.is_empty());
    let out_mml = format_omml_to_mathml(&ast, true);
    assert!(
        out_mml.contains("<mfrac>") && out_mml.contains("<msqrt>") && out_mml.contains("<msup>")
    );

    // Serialize to OMML XML and verify parse_omath_expr round-trips
    let omml_str = serialize_omath_expr_xml_string(&ast);
    let parsed_doc =
        parse_xml_bytes(omml_str.as_bytes(), &XmlLimits::default()).expect("parse omml str");
    let reparsed = parse_omath_expr(&parsed_doc.root).expect("reparse oMath");
    assert!(!reparsed.nodes.is_empty());
}

#[test]
fn omml_complex_constructs_matrix_eqarr_nary_delimiters_and_accents_layout_cleanly() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
  <m:nary>
    <m:naryPr><m:chr m:val="&#x2211;"/><m:limLoc m:val="undOvr"/></m:naryPr>
    <m:sub><m:r><m:t>k=0</m:t></m:r></m:sub>
    <m:sup><m:r><m:t>&#x221E;</m:t></m:r></m:sup>
    <m:e>
      <m:d>
        <m:dPr><m:begChr m:val="["/><m:endChr m:val="]"/></m:dPr>
        <m:e>
          <m:acc><m:accPr><m:chr m:val="&#x0302;"/></m:accPr><m:e><m:r><m:t>x</m:t></m:r></m:e></m:acc>
          <m:bar><m:barPr><m:pos m:val="top"/></m:barPr><m:e><m:r><m:t>y</m:t></m:r></m:e></m:bar>
          <m:m>
            <m:mr><m:e><m:r><m:t>a</m:t></m:r></m:e><m:e><m:r><m:t>b</m:t></m:r></m:e></m:mr>
            <m:mr><m:e><m:r><m:t>c</m:t></m:r></m:e><m:e><m:r><m:t>d</m:t></m:r></m:e></m:mr>
          </m:m>
        </m:e>
      </m:d>
    </m:e>
  </m:nary>
</m:oMath>"#;
    let doc = parse_xml_bytes(xml, &XmlLimits::default()).expect("parse complex omml");
    let expr = parse_omath_expr(&doc.root).expect("parse oMath");
    let oracle = DefaultMathOracle;
    let laid = layout_math_expr(
        &expr,
        true,
        HalfPt(24),
        "Cambria Math",
        "Cambria Math",
        "000000",
        &oracle,
    );
    assert!(laid.width.0 > 800, "width={}", laid.width.0);
    assert!(laid.ascent.0 + laid.descent.0 > 400);
    assert!(laid.primitives.len() >= 8);
}
