// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use docx4_omml::{
    layout_math_expr, parse_omath_expr, DefaultMathOracle, MathExpr, MathNode, MathRun,
    MathStyleVariant, MAX_OMML_DEPTH,
};
use docx4_units::HalfPt;
use docx4_xml::{parse_xml_str, XmlLimits};

#[test]
fn omml_caps_ast_and_typeset_recursion_at_64_without_u8_overflow() {
    let mut xml = String::from(
        "<m:oMath xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\">",
    );
    for _ in 0..300 {
        xml.push_str("<m:rad><m:e>");
    }
    xml.push_str("<m:r><m:t>x</m:t></m:r>");
    for _ in 0..300 {
        xml.push_str("</m:e></m:rad>");
    }
    xml.push_str("</m:oMath>");

    let lim = XmlLimits {
        max_depth: 1024,
        ..XmlLimits::default()
    };
    let doc = parse_xml_str(&xml, &lim).unwrap();
    let parsed = parse_omath_expr(&doc.root).unwrap();
    let laid = layout_math_expr(
        &parsed,
        true,
        HalfPt(22),
        "Cambria Math",
        "Noto Sans KR",
        "000000",
        &DefaultMathOracle,
    );
    assert!(laid.hit_atoms.iter().all(|a| a.depth <= MAX_OMML_DEPTH));

    let mut deep_node = MathNode::Run(MathRun {
        text: String::from("z"),
        normal_text: false,
        style_variant: MathStyleVariant::AutoMathItalic,
        color_hex: None,
        size_hps: None,
    });
    for _ in 0..300 {
        deep_node = MathNode::Accent {
            chr: '^',
            base: vec![deep_node],
        };
    }
    let synthetic = MathExpr {
        nodes: vec![deep_node],
    };
    let laid_deep = layout_math_expr(
        &synthetic,
        true,
        HalfPt(22),
        "Cambria Math",
        "Noto Sans KR",
        "000000",
        &DefaultMathOracle,
    );
    assert!(laid_deep.width.0 >= 0);
}
