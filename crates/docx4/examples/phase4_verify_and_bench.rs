// SPDX-License-Identifier: MIT OR Apache-2.0
//! Phase 4 Verification, 5-Iteration Interleaved Release Benchmarks, and 150-DPI Vector & Math
//! Showcase Exporter (`docx4_phase4_drawingml_omml_150dpi.png` + `docx4_phase4_showcase.docx`).

use std::env;
use std::fs;
#[inline(never)]
fn black_box<T>(x: T) -> T {
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    x
}
use std::time::Instant;

use docx4::prelude::*;
use docx4::{
    hit_test_page_linear_baseline, layout_math_expr, parse_drawing_scene, parse_omath_para,
    FlattenedShape, HalfPt, HitProbeOverlay, MathMetricsOracle, PagePixelRenderer,
    TrueTypeFontRegistry, XmlLimits,
};
use docx4_drawing::{min_dist_to_polyline, point_in_polygon_nonzero};
use docx4_omml::DefaultMathOracle;
use docx4_xml::parse_xml_str;

fn median_u128(mut vals: Vec<u128>) -> (u128, u128, u128) {
    vals.sort_unstable();
    let lo = vals[0];
    let hi = *vals.last().unwrap();
    let mid = vals[vals.len() / 2];
    (mid, lo, hi)
}

fn median_f64(mut vals: Vec<f64>) -> (f64, f64, f64) {
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let lo = vals[0];
    let hi = *vals.last().unwrap();
    let mid = vals[vals.len() / 2];
    (mid, lo, hi)
}

struct XorShift64(u64);

impl XorShift64 {
    #[inline]
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 16) as u32
    }
}

/// Unfiltered linear `O(S * V)` reverse painter-order baseline without `grid_mask64` bitboard
/// or `AabbTwip` bounding-box pruning, used to measure 8x8 bitboard acceleration and prove equivalence.
fn hit_test_drawing_linear_unpruned(
    shapes: &[FlattenedShape],
    local_pt: PointTwip,
) -> Option<(u16, u8, bool)> {
    for sh in shapes.iter().rev() {
        let in_txbx = sh
            .textbox_rect
            .map(|r| r.contains(local_pt))
            .unwrap_or(false);

        for (poly, _) in &sh.arrowhead_polygons {
            if point_in_polygon_nonzero(local_pt, poly) {
                return Some((sh.shape_id, sh.group_depth, in_txbx));
            }
        }
        for contour in &sh.contours {
            if contour.closed {
                if contour.fill_hex.is_some() && point_in_polygon_nonzero(local_pt, &contour.points)
                {
                    return Some((sh.shape_id, sh.group_depth, in_txbx));
                }
                if let Some((_, sw, _)) = &contour.stroke {
                    let tol = (sw.0 / 2).max(48);
                    if min_dist_to_polyline(local_pt, &contour.points, true) <= tol {
                        return Some((sh.shape_id, sh.group_depth, in_txbx));
                    }
                }
            } else {
                let tol = contour
                    .stroke
                    .as_ref()
                    .map(|(_, sw, _)| (sw.0 / 2).max(60))
                    .unwrap_or(60);
                if min_dist_to_polyline(local_pt, &contour.points, false) <= tol {
                    return Some((sh.shape_id, sh.group_depth, in_txbx));
                }
            }
        }
    }
    None
}

/// Unfiltered linear `O(A)` scan over `LaidOutMath::hit_atoms` without `grid_mask64` 8x8 bitboard pruning.
fn hit_test_math_linear_unpruned(
    math: &LaidOutMath,
    local_pt: PointTwip,
) -> Option<(u16, MathAtomRole, usize)> {
    let mut best = None;
    let mut best_key = (0u8, i64::MIN);
    for hb in &math.hit_atoms {
        if !hb.bounds.inflate(Twip(24)).contains(local_pt) {
            continue;
        }
        let key = (hb.depth, -hb.bounds.area_i64());
        if best.is_none() || key > best_key {
            best_key = key;
            best = Some(hb);
        }
    }
    let chosen = best?;
    let utf8_offset = if chosen.char_x_splits.is_empty() {
        let mid = chosen.bounds.min_x.0 + chosen.bounds.width().0 / 2;
        if local_pt.x.0 <= mid {
            chosen.utf8_start
        } else {
            chosen.utf8_end
        }
    } else {
        let mut picked_off = chosen.utf8_end;
        let mut prev_x = chosen.bounds.min_x;
        let mut prev_off = chosen.utf8_start;
        for &(right_x, end_off) in &chosen.char_x_splits {
            let mid = (prev_x.0 + right_x.0) / 2;
            if local_pt.x.0 < mid {
                picked_off = prev_off;
                break;
            }
            prev_x = right_x;
            prev_off = end_off;
        }
        picked_off
    };
    Some((chosen.atom_id, chosen.role, utf8_offset))
}

fn build_36_shape_multi_group_scene() -> DrawingScene {
    let mut children_xml = String::new();
    let presets = [
        "roundRect",
        "flowChartDecision",
        "hexagon",
        "rightArrow",
        "chevron",
        "parallelogram",
    ];
    for row in 0..6usize {
        let gy = (row as i64) * 420_000;
        children_xml.push_str(&format!(
            "<wpg:wgp><wpg:grpSpPr><a:xfrm><a:off x=\"0\" y=\"{gy}\"/><a:ext cx=\"5715000\" cy=\"380000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"5715000\" cy=\"380000\"/></a:xfrm></wpg:grpSpPr>"
        ));
        for col in 0..6usize {
            let id = (row * 6 + col + 1) as u32;
            let gx = (col as i64) * 940_000 + 25_000;
            let prst = presets[(row + col) % presets.len()];
            if col == 5 {
                children_xml.push_str(&format!(
                    "<wps:wsp><wps:cNvPr id=\"{id}\" name=\"Conn_{id}\"/><wps:spPr><a:xfrm><a:off x=\"{gx}\" y=\"60000\"/><a:ext cx=\"820000\" cy=\"220000\"/></a:xfrm><a:prstGeom prst=\"bentConnector3\"><a:avLst/></a:prstGeom><a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"C55A11\"/></a:solidFill><a:prstDash val=\"dash\"/><a:tailEnd type=\"stealth\" w=\"med\" len=\"med\"/></a:ln></wps:spPr></wps:wsp>"
                ));
            } else {
                children_xml.push_str(&format!(
                    "<wps:wsp><wps:cNvPr id=\"{id}\" name=\"Node_{id}\"/><wps:spPr><a:xfrm><a:off x=\"{gx}\" y=\"25000\"/><a:ext cx=\"820000\" cy=\"310000\"/></a:xfrm><a:prstGeom prst=\"{prst}\"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val=\"DCE6F2\"/></a:solidFill><a:ln w=\"12700\"><a:solidFill><a:srgbClr val=\"1F4E79\"/></a:solidFill></a:ln></wps:spPr><wps:txbx><w:txbxContent><w:p><w:r><w:t>N{id}</w:t></w:r></w:p></w:txbxContent></wps:txbx></wps:wsp>"
                ));
            }
        }
        children_xml.push_str("</wpg:wgp>");
    }

    let xml = format!(
        "<w:drawing xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:wpg=\"http://schemas.microsoft.com/office/word/2010/wordprocessingGroup\" xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\"><wp:inline><wp:extent cx=\"5715000\" cy=\"2540000\"/><a:graphic><a:graphicData><wpg:wgp><wpg:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"5715000\" cy=\"2540000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"5715000\" cy=\"2540000\"/></a:xfrm></wpg:grpSpPr>{children_xml}</wpg:wgp></a:graphicData></a:graphic></wp:inline></w:drawing>"
    );
    let parsed = parse_xml_str(&xml, &XmlLimits::default()).expect("valid 36-shape XML");
    parse_drawing_scene(&parsed.root).expect("expected 36-shape DrawingScene")
}

fn build_deep_benchmark_omml() -> LaidOutMath {
    let xml = concat!(
        "<m:oMathPara xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\">",
        "<m:oMath>",
        "<m:r><m:t>x=</m:t></m:r>",
        "<m:f><m:num><m:r><m:t>-b±</m:t></m:r>",
        "<m:rad><m:radPr><m:degHide m:val=\"0\"/></m:radPr><m:deg><m:r><m:t>2</m:t></m:r></m:deg>",
        "<m:e><m:sSup><m:e><m:r><m:t>b</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup><m:r><m:t>-4ac</m:t></m:r></m:e></m:rad></m:num>",
        "<m:den><m:r><m:t>2a</m:t></m:r></m:den></m:f>",
        "<m:r><m:t>+</m:t></m:r>",
        "<m:nary><m:naryPr><m:chr m:val=\"∑\"/><m:limLoc m:val=\"undOvr\"/></m:naryPr>",
        "<m:sub><m:r><m:t>k=1</m:t></m:r></m:sub><m:sup><m:r><m:t>N</m:t></m:r></m:sup>",
        "<m:e><m:d><m:dPr><m:begChr m:val=\"[\"/><m:endChr m:val=\"]\"/></m:dPr><m:e>",
        "<m:m><m:mr><m:e><m:r><m:t>α</m:t></m:r></m:e><m:e><m:r><m:t>-β</m:t></m:r></m:e></m:mr>",
        "<m:mr><m:e><m:r><m:t>γ</m:t></m:r></m:e><m:e><m:r><m:t>δ</m:t></m:r></m:e></m:mr></m:m>",
        "</m:e></m:d></m:e></m:nary>",
        "<m:r><m:t>+</m:t></m:r>",
        "<m:nary><m:naryPr><m:chr m:val=\"∫\"/><m:limLoc m:val=\"subSup\"/></m:naryPr>",
        "<m:sub><m:r><m:t>-∞</m:t></m:r></m:sub><m:sup><m:r><m:t>+∞</m:t></m:r></m:sup>",
        "<m:e><m:sSup><m:e><m:r><m:t>e</m:t></m:r></m:e><m:sup><m:r><m:t>-x</m:t></m:r></m:sup></m:sSup><m:r><m:t>dx</m:t></m:r></m:e></m:nary>",
        "</m:oMath></m:oMathPara>"
    );
    let parsed = parse_xml_str(xml, &XmlLimits::default()).unwrap();
    let mp = parse_omath_para(&parsed.root).unwrap();
    layout_math_expr(
        &mp.expressions[0],
        true,
        HalfPt(22),
        "Carlito",
        "Noto Sans CJK KR",
        "1E293B",
        &DefaultMathOracle as &dyn MathMetricsOracle,
    )
}

fn build_phase4_showcase_docx() -> Docx {
    let eq_quadratic_matrix = concat!(
        "<m:r><m:t>x=</m:t></m:r>",
        "<m:f>",
        "<m:num><m:r><m:t>-b±</m:t></m:r>",
        "<m:rad><m:radPr><m:degHide m:val=\"0\"/></m:radPr>",
        "<m:deg><m:r><m:t>2</m:t></m:r></m:deg>",
        "<m:e><m:sSup><m:e><m:r><m:t>b</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup><m:r><m:t>-4ac</m:t></m:r></m:e>",
        "</m:rad></m:num>",
        "<m:den><m:r><m:t>2a</m:t></m:r></m:den>",
        "</m:f>",
        "<m:r><m:t>+</m:t></m:r>",
        "<m:nary><m:naryPr><m:chr m:val=\"∑\"/><m:limLoc m:val=\"undOvr\"/></m:naryPr>",
        "<m:sub><m:r><m:t>k=1</m:t></m:r></m:sub>",
        "<m:sup><m:r><m:t>N</m:t></m:r></m:sup>",
        "<m:e><m:d><m:dPr><m:begChr m:val=\"[\"/><m:endChr m:val=\"]\"/></m:dPr><m:e>",
        "<m:m>",
        "<m:mr><m:e><m:sSub><m:e><m:r><m:t>α</m:t></m:r></m:e><m:sub><m:r><m:t>k</m:t></m:r></m:sub></m:sSub></m:e><m:e><m:r><m:t>-β</m:t></m:r></m:e></m:mr>",
        "<m:mr><m:e><m:r><m:t>γ</m:t></m:r></m:e><m:e><m:sSup><m:e><m:r><m:t>δ</m:t></m:r></m:e><m:sup><m:r><m:t>k</m:t></m:r></m:sup></m:sSup></m:e></m:mr>",
        "</m:m>",
        "</m:e></m:d></m:e>",
        "</m:nary>"
    );

    let eq_fourier_gaussian = concat!(
        "<m:acc><m:accPr><m:chr m:val=\"^\"/></m:accPr><m:e><m:r><m:t>f</m:t></m:r></m:e></m:acc>",
        "<m:d><m:dPr><m:begChr m:val=\"(\"/><m:endChr m:val=\")\"/></m:dPr><m:e><m:r><m:t>ω</m:t></m:r></m:e></m:d>",
        "<m:r><m:t>=</m:t></m:r>",
        "<m:f>",
        "<m:num><m:r><m:t>1</m:t></m:r></m:num>",
        "<m:den><m:rad><m:e><m:r><m:t>2π</m:t></m:r></m:e></m:rad></m:den>",
        "</m:f>",
        "<m:nary><m:naryPr><m:chr m:val=\"∫\"/><m:limLoc m:val=\"subSup\"/></m:naryPr>",
        "<m:sub><m:r><m:t>-∞</m:t></m:r></m:sub>",
        "<m:sup><m:r><m:t>+∞</m:t></m:r></m:sup>",
        "<m:e>",
        "<m:r><m:t>f(t)</m:t></m:r>",
        "<m:sSup><m:e><m:r><m:t>e</m:t></m:r></m:e><m:sup><m:r><m:t>-iωt</m:t></m:r></m:sup></m:sSup>",
        "<m:r><m:t>dt</m:t></m:r>",
        "</m:e></m:nary>"
    );

    let top_pipeline_diagram_xml = concat!(
        "<w:p><w:pPr><w:jc w:val=\"left\"/><w:spacing w:before=\"80\" w:after=\"80\"/></w:pPr>",
        "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">",
        "<wp:extent cx=\"4635500\" cy=\"1460500\"/>",
        "<wp:docPr id=\"400\" name=\"Phase4VectorPipeline\"/>",
        "<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/officeDocument/2006/wordprocessingGroup\">",
        "<wpg:wgp>",
        "<wpg:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"4635500\" cy=\"1460500\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"9000000\" cy=\"2500000\"/></a:xfrm></wpg:grpSpPr>",
        "<wps:wsp><wps:cNvPr id=\"401\" name=\"Stage1Textbox\"/>",
        "<wps:spPr><a:xfrm><a:off x=\"60000\" y=\"140000\"/><a:ext cx=\"2420000\" cy=\"1480000\"/></a:xfrm>",
        "<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val 14000\"/></a:avLst></a:prstGeom>",
        "<a:solidFill><a:srgbClr val=\"EFF6FF\"/></a:solidFill>",
        "<a:ln w=\"22225\"><a:solidFill><a:srgbClr val=\"1D4ED8\"/></a:solidFill></a:ln></wps:spPr>",
        "<wps:txbx><w:txbxContent>",
        "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"24\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"1E3A8A\"/><w:sz w:val=\"18\"/></w:rPr><w:t>1. DrawingML 그룹</w:t></w:r></w:p>",
        "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"0\"/></w:pPr><w:r><w:rPr><w:color w:val=\"334155\"/><w:sz w:val=\"15\"/></w:rPr><w:t>Q16 아핀·텍스트상자</w:t></w:r></w:p>",
        "</w:txbxContent></wps:txbx>",
        "<wps:bodyPr anchor=\"ctr\" lIns=\"45720\" tIns=\"38100\" rIns=\"45720\" bIns=\"38100\"/></wps:wsp>",
        "<wps:wsp><wps:cNvPr id=\"402\" name=\"ArrowStage1To2\"/>",
        "<wps:spPr><a:xfrm><a:off x=\"2550000\" y=\"620000\"/><a:ext cx=\"660000\" cy=\"520000\"/></a:xfrm>",
        "<a:prstGeom prst=\"rightArrow\"><a:avLst/></a:prstGeom>",
        "<a:solidFill><a:srgbClr val=\"2563EB\"/></a:solidFill>",
        "<a:ln w=\"12700\"><a:solidFill><a:srgbClr val=\"1E40AF\"/></a:solidFill></a:ln></wps:spPr></wps:wsp>",
        "<wpg:wgp>",
        "<wpg:grpSpPr><a:xfrm><a:off x=\"3280000\" y=\"140000\"/><a:ext cx=\"5660000\" cy=\"1480000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"5660000\" cy=\"1480000\"/></a:xfrm></wpg:grpSpPr>",
        "<wps:wsp><wps:cNvPr id=\"403\" name=\"Stage2Textbox\"/>",
        "<wps:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"2460000\" cy=\"1480000\"/></a:xfrm>",
        "<a:prstGeom prst=\"flowChartProcess\"><a:avLst/></a:prstGeom>",
        "<a:solidFill><a:srgbClr val=\"ECFDF5\"/></a:solidFill>",
        "<a:ln w=\"22225\"><a:solidFill><a:srgbClr val=\"047857\"/></a:solidFill></a:ln></wps:spPr>",
        "<wps:txbx><w:txbxContent>",
        "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"24\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"065F46\"/><w:sz w:val=\"18\"/></w:rPr><w:t>2. OMML 수식 조판</w:t></w:r></w:p>",
        "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"0\"/></w:pPr><w:r><w:rPr><w:color w:val=\"334155\"/><w:sz w:val=\"15\"/></w:rPr><w:t>TeX 박스·벡터 근호</w:t></w:r></w:p>",
        "</w:txbxContent></wps:txbx>",
        "<wps:bodyPr anchor=\"ctr\" lIns=\"45720\" tIns=\"38100\" rIns=\"45720\" bIns=\"38100\"/></wps:wsp>",
        "<wps:wsp><wps:cNvPr id=\"404\" name=\"ArrowStage2To3\"/>",
        "<wps:spPr><a:xfrm><a:off x=\"2540000\" y=\"480000\"/><a:ext cx=\"600000\" cy=\"520000\"/></a:xfrm>",
        "<a:prstGeom prst=\"chevron\"><a:avLst/></a:prstGeom>",
        "<a:solidFill><a:srgbClr val=\"059669\"/></a:solidFill></wps:spPr></wps:wsp>",
        "<wps:wsp><wps:cNvPr id=\"405\" name=\"Stage3Textbox\"/>",
        "<wps:spPr><a:xfrm><a:off x=\"3220000\" y=\"0\"/><a:ext cx=\"2440000\" cy=\"1480000\"/></a:xfrm>",
        "<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val 14000\"/></a:avLst></a:prstGeom>",
        "<a:solidFill><a:srgbClr val=\"FEF3C7\"/></a:solidFill>",
        "<a:ln w=\"22225\"><a:solidFill><a:srgbClr val=\"B45309\"/></a:solidFill></a:ln></wps:spPr>",
        "<wps:txbx><w:txbxContent>",
        "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"24\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"92400E\"/><w:sz w:val=\"18\"/></w:rPr><w:t>3. 150 DPI 래스터</w:t></w:r></w:p>",
        "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"0\"/></w:pPr><w:r><w:rPr><w:color w:val=\"334155\"/><w:sz w:val=\"15\"/></w:rPr><w:t>4x AA·8x8 비트보드</w:t></w:r></w:p>",
        "</w:txbxContent></wps:txbx>",
        "<wps:bodyPr anchor=\"ctr\" lIns=\"45720\" tIns=\"38100\" rIns=\"45720\" bIns=\"38100\"/></wps:wsp>",
        "</wpg:wgp>",
        "<wps:wsp><wps:cNvPr id=\"406\" name=\"FeedbackDashedConnector\"/>",
        "<wps:spPr><a:xfrm flipV=\"1\"><a:off x=\"1250000\" y=\"1820000\"/><a:ext cx=\"6450000\" cy=\"420000\"/></a:xfrm>",
        "<a:prstGeom prst=\"bentConnector3\"><a:avLst><a:gd name=\"adj1\" fmla=\"val 50000\"/></a:avLst></a:prstGeom>",
        "<a:ln w=\"22225\"><a:solidFill><a:srgbClr val=\"DC2626\"/></a:solidFill><a:prstDash val=\"dash\"/><a:headEnd type=\"stealth\" w=\"med\" len=\"med\"/><a:tailEnd type=\"oval\" w=\"sm\" len=\"sm\"/></a:ln></wps:spPr></wps:wsp>",
        "</wpg:wgp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
    );

    let custom_bezier_banner_xml = concat!(
        "<w:p><w:pPr><w:jc w:val=\"left\"/><w:spacing w:before=\"20\" w:after=\"120\"/></w:pPr>",
        "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">",
        "<wp:extent cx=\"4635500\" cy=\"762000\"/>",
        "<wp:docPr id=\"450\" name=\"CustomGeomAndRotatedShapes\"/>",
        "<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/officeDocument/2006/wordprocessingGroup\">",
        "<wpg:wgp><wpg:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"4635500\" cy=\"762000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"4635500\" cy=\"762000\"/></a:xfrm></wpg:grpSpPr>",
        "<wps:wsp><wps:cNvPr id=\"451\" name=\"CustomBezierWave\"/><wps:spPr>",
        "<a:xfrm><a:off x=\"38100\" y=\"76200\"/><a:ext cx=\"1619250\" cy=\"609600\"/></a:xfrm>",
        "<a:custGeom><a:pathLst><a:path w=\"1000\" h=\"360\">",
        "<a:moveTo><a:pt x=\"0\" y=\"75\"/></a:moveTo>",
        "<a:cubicBezTo><a:pt x=\"330\" y=\"0\"/><a:pt x=\"670\" y=\"150\"/><a:pt x=\"1000\" y=\"75\"/></a:cubicBezTo>",
        "<a:lnTo><a:pt x=\"1000\" y=\"345\"/></a:lnTo>",
        "<a:lnTo><a:pt x=\"0\" y=\"345\"/></a:lnTo>",
        "<a:close/></a:path></a:pathLst></a:custGeom>",
        "<a:solidFill><a:srgbClr val=\"E0E7FF\"/></a:solidFill>",
        "<a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"4338CA\"/></a:solidFill></a:ln></wps:spPr>",
        "<wps:txbx><w:txbxContent><w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"312E81\"/><w:sz w:val=\"16\"/></w:rPr><w:t>a:custGeom 3차 베지어</w:t></w:r></w:p></w:txbxContent></wps:txbx>",
        "<wps:bodyPr anchor=\"b\" tIns=\"101600\" bIns=\"50800\" lIns=\"38100\" rIns=\"38100\"/></wps:wsp>",
        "<wps:wsp><wps:cNvPr id=\"452\" name=\"RotatedHexagon\"/><wps:spPr>",
        "<a:xfrm rot=\"480000\"><a:off x=\"1809750\" y=\"95250\"/><a:ext cx=\"1524000\" cy=\"558800\"/></a:xfrm>",
        "<a:prstGeom prst=\"hexagon\"><a:avLst/></a:prstGeom>",
        "<a:solidFill><a:srgbClr val=\"FCE7F3\"/></a:solidFill>",
        "<a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"BE185D\"/></a:solidFill></a:ln></wps:spPr>",
        "<wps:txbx><w:txbxContent><w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"831843\"/><w:sz w:val=\"15\"/></w:rPr><w:t>Q16 회전 다각형 (+8°)</w:t></w:r></w:p></w:txbxContent></wps:txbx>",
        "<wps:bodyPr anchor=\"ctr\" lIns=\"38100\" rIns=\"38100\"/></wps:wsp>",
        "<wps:wsp><wps:cNvPr id=\"453\" name=\"BidirectionalArrowConnector\"/><wps:spPr>",
        "<a:xfrm><a:off x=\"3486150\" y=\"381000\"/><a:ext cx=\"1085850\" cy=\"0\"/></a:xfrm>",
        "<a:prstGeom prst=\"straightConnector1\"><a:avLst/></a:prstGeom>",
        "<a:ln w=\"25400\"><a:solidFill><a:srgbClr val=\"0F766E\"/></a:solidFill><a:prstDash val=\"dashDot\"/><a:headEnd type=\"diamond\" w=\"med\" len=\"med\"/><a:tailEnd type=\"triangle\" w=\"lg\" len=\"lg\"/></a:ln></wps:spPr></wps:wsp>",
        "</wpg:wgp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
    );

    Docx::builder()
        .header("docx4 Phase 4 Vector & Math Showcase | DrawingML wpg:wgp, Custom Bezier & ECMA-376 m:oMath")
        .page_x_of_y_footer("ECMA-376 Vector & Math Canvas (1240 x 1754 px @ 150 DPI)")
        .heading1("1. DrawingML 계층형 도형 그룹(wpg:wgp) 및 벡터 파이프라인")
        .paragraph("Phase 4는 외부 크레이트 0개 원칙을 유지한 채 Q16 고정소수점 2D 아핀 그룹 변환, 다단 텍스트상자(wps:txbx), 회전 화살촉·16슬롯 점선 커넥터, 4x 서브스캔라인 안티앨리어싱 폴리곤 래스터라이저를 통합합니다.")
        .raw_body_xml(top_pipeline_diagram_xml)
        .raw_body_xml(custom_bezier_banner_xml)
        .heading2_with_bookmark("2. ECMA-376 Office Math (m:oMath) 수식 조판 및 서브아톰 역매핑", "SecOmml", 401)
        .omml_display_equation(eq_quadratic_matrix)
        .omml_display_equation(eq_fourier_gaussian)
        .paragraph_with_inline_omml(
            "본문 줄 내부에 삽입된 인라인 오일러 항등식 ",
            "<m:sSup><m:e><m:r><m:t>e</m:t></m:r></m:e><m:sup><m:r><m:t>iπ</m:t></m:r></m:sup></m:sSup><m:r><m:t>+1=0</m:t></m:r>",
            " 은 한글·영문 글리프 베이스라인 및 줄 높이와 자동 동기화됩니다.",
        )
        .table_with_vmerge(
            &[2100, 4426, 2500],
            &["Phase 4 영역", "저수준 비트·기하학 구현 메커니즘", "실측 검증"],
            &[
                vec![
                    ("DrawingML 벡터", Some(true)),
                    ("중첩 wpg:wgp Q16 아핀 합성 + a:custGeom 3차 베지어 테셀레이션", None),
                    ("8x8 비트보드 역매핑", None),
                ],
                vec![
                    ("", Some(false)),
                    ("DashPatternBits 16슬롯 원형 시프트 점선 + 회전 화살촉 트리밍", None),
                    ("4x 서브스캔라인 AA", None),
                ],
                vec![
                    ("Office Math", Some(true)),
                    ("TeX 재귀 박스 모델(분수·근호·적분·총합·신축 괄호·행렬·악센트)", None),
                    ("서브아톰 16종 식별", None),
                ],
                vec![
                    ("", Some(false)),
                    ("HitContainerTag 2비트 상위 태그(Body / Textbox / Table / oMath)", None),
                    ("BitChunk64 색인 통합", None),
                ],
            ],
        )
        .build()
        .expect("Phase 4 showcase build failed")
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let out_png = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| "artifacts/docx4_phase4_drawingml_omml_150dpi.png".to_string());
    let out_docx = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| "artifacts/docx4_phase4_showcase.docx".to_string());

    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();

    let scene36 = build_36_shape_multi_group_scene();
    assert_eq!(scene36.shapes.len(), 36);
    let mut rng = XorShift64(0xD0C4_2026_0004_A11E);
    let mut shape_queries = Vec::with_capacity(40_000);
    let w_span = (scene36.extent_width.0 + 200).max(1) as u32;
    let h_span = (scene36.extent_height.0 + 200).max(1) as u32;
    for _ in 0..40_000 {
        let px = (rng.next_u32() % w_span) as i32 - 100;
        let py = (rng.next_u32() % h_span) as i32 - 100;
        shape_queries.push(PointTwip::new(px, py));
    }
    let mut shape_hits_count = 0usize;
    for &pt in &shape_queries {
        let lin = hit_test_drawing_linear_unpruned(&scene36.shapes, pt);
        let bit = scene36
            .hit_test_local(pt)
            .map(|h| (h.shape_id, h.group_depth, h.in_textbox_area));
        assert_eq!(lin, bit, "vector shape hit mismatch at {:?}", pt);
        if bit.is_some() {
            shape_hits_count += 1;
        }
    }

    let mut vec_lin_us = Vec::with_capacity(5);
    let mut vec_bit_us = Vec::with_capacity(5);
    let mut vec_checksum = 0u64;
    for _ in 0..5 {
        let t0 = Instant::now();
        let mut acc_a = 0u64;
        for &pt in black_box(&shape_queries) {
            if let Some((sid, depth, tb)) = hit_test_drawing_linear_unpruned(&scene36.shapes, pt) {
                acc_a = acc_a.wrapping_add(((sid as u64) << 4) ^ (depth as u64) ^ (tb as u64));
            }
        }
        vec_lin_us.push(t0.elapsed().as_micros());

        let t1 = Instant::now();
        let mut acc_b = 0u64;
        for &pt in black_box(&shape_queries) {
            if let Some(h) = scene36.hit_test_local(pt) {
                acc_b = acc_b.wrapping_add(
                    ((h.shape_id as u64) << 4)
                        ^ (h.group_depth as u64)
                        ^ (h.in_textbox_area as u64),
                );
            }
        }
        vec_bit_us.push(t1.elapsed().as_micros());
        assert_eq!(acc_a, acc_b);
        vec_checksum ^= acc_b;
    }
    let (vlin_med, vlin_lo, vlin_hi) = median_u128(vec_lin_us);
    let (vbit_med, vbit_lo, vbit_hi) = median_u128(vec_bit_us);
    println!(
        "BENCH_DRAWINGML_HITTEST_40K: shapes=36, positive_hits={}/40000, linear_median={}us ({}..{}us), bitboard8x8_median={}us ({}..{}us), speedup={:.2}x, ns_per_query={:.1}, checksum={:#x}",
        shape_hits_count,
        vlin_med,
        vlin_lo,
        vlin_hi,
        vbit_med,
        vbit_lo,
        vbit_hi,
        (vlin_med as f64) / (vbit_med.max(1) as f64),
        (vbit_med as f64 * 1000.0) / 40_000.0,
        vec_checksum
    );

    let deep_math = build_deep_benchmark_omml();
    let mut math_queries = Vec::with_capacity(40_000);
    let mw = (deep_math.width.0 + 80).max(1) as u32;
    let mh = (deep_math.total_height().0 + 80).max(1) as u32;
    for _ in 0..40_000 {
        let px = (rng.next_u32() % mw) as i32 - 40;
        let py = (rng.next_u32() % mh) as i32 - 40;
        math_queries.push(PointTwip::new(px, py));
    }

    let mut math_hits_count = 0usize;
    for &pt in &math_queries {
        let lin = hit_test_math_linear_unpruned(&deep_math, pt);
        let bit = deep_math
            .hit_test_local_fast(pt)
            .map(|h| (h.atom_id, h.role, h.utf8_offset));
        assert_eq!(lin, bit, "oMath sub-atom hit mismatch at {:?}", pt);
        if bit.is_some() {
            math_hits_count += 1;
        }
    }

    let mut m_lin_us = Vec::with_capacity(5);
    let mut m_bit_us = Vec::with_capacity(5);
    let mut m_checksum = 0u64;
    for _ in 0..5 {
        let t0 = Instant::now();
        let mut acc_a = 0u64;
        for &pt in black_box(&math_queries) {
            if let Some((aid, role, off)) = hit_test_math_linear_unpruned(&deep_math, pt) {
                acc_a =
                    acc_a.wrapping_add(((aid as u64) << 8) ^ ((role as u64) << 4) ^ (off as u64));
            }
        }
        m_lin_us.push(t0.elapsed().as_micros());

        let t1 = Instant::now();
        let mut acc_b = 0u64;
        for &pt in black_box(&math_queries) {
            if let Some(h) = deep_math.hit_test_local_fast(pt) {
                acc_b = acc_b.wrapping_add(
                    ((h.atom_id as u64) << 8) ^ ((h.role as u64) << 4) ^ (h.utf8_offset as u64),
                );
            }
        }
        m_bit_us.push(t1.elapsed().as_micros());
        assert_eq!(acc_a, acc_b);
        m_checksum ^= acc_b;
    }
    let (mlin_med, mlin_lo, mlin_hi) = median_u128(m_lin_us);
    let (mbit_med, mbit_lo, mbit_hi) = median_u128(m_bit_us);
    println!(
        "BENCH_OMML_SUBATOM_HITTEST_40K: atoms={}, positive_hits={}/40000, linear_median={}us ({}..{}us), bitboard8x8_median={}us ({}..{}us), speedup={:.2}x, ns_per_query={:.1}, checksum={:#x}",
        deep_math.hit_atoms.len(),
        math_hits_count,
        mlin_med,
        mlin_lo,
        mlin_hi,
        mbit_med,
        mbit_lo,
        mbit_hi,
        (mlin_med as f64) / (mbit_med.max(1) as f64),
        (mbit_med as f64 * 1000.0) / 40_000.0,
        m_checksum
    );

    let mut big_builder =
        Docx::builder().header("Phase 4 8000-Block Vector & Math Query Benchmark");
    for idx in 0..8_000usize {
        if matches!(idx, 711 | 2409 | 5188 | 7603) {
            big_builder = big_builder.omml_display_equation(
                "<m:nary><m:naryPr><m:chr m:val=\"∫\"/><m:limLoc m:val=\"subSup\"/></m:naryPr><m:sub><m:r><m:t>0</m:t></m:r></m:sub><m:sup><m:r><m:t>∞</m:t></m:r></m:sup><m:e><m:r><m:t> 고유값스펙트럼(ω)dω</m:t></m:r></m:e></m:nary>",
            );
        } else if idx % 250 == 0 {
            big_builder = big_builder.drawingml_group_architecture_diagram(
                "벡터노드",
                "Q16아핀",
                "중간계층",
                "비트보드",
                "출력계층",
                "래스터화",
            );
        } else {
            big_builder = big_builder.paragraph(&format!(
                "문단 #{idx} 일반 기술 사양 본문 데이터 블록 및 레이아웃 캐시 검증 레코드입니다."
            ));
        }
    }
    let mut big_docx = big_builder
        .build()
        .expect("8000-block Phase 4 corpus build");
    let q_math = DocumentQuery::new()
        .with_display_math()
        .all_tokens(&["nary", "고유값스펙트럼"]);
    let q_math_unopt = q_math.clone().disable_optimizer_pushdown();

    let mut q_full_us = Vec::with_capacity(5);
    let mut q_zone_us = Vec::with_capacity(5);
    for _ in 0..5 {
        let t0 = Instant::now();
        let r0 = big_docx.execute_query(&q_math_unopt);
        q_full_us.push(t0.elapsed().as_micros());

        let t1 = Instant::now();
        let r1 = big_docx.execute_query(&q_math);
        q_zone_us.push(t1.elapsed().as_micros());
        assert_eq!(r0.hits.len(), 4);
        assert_eq!(r1.hits.len(), 4);
    }

    big_docx.build_secondary_index();
    let mut q_full2_us = Vec::with_capacity(5);
    let mut q_bitchunk_us = Vec::with_capacity(5);
    let mut last_explain = None;
    for _ in 0..5 {
        let t0 = Instant::now();
        let r0 = big_docx.execute_query(&q_math_unopt);
        q_full2_us.push(t0.elapsed().as_micros());

        let t1 = Instant::now();
        let r2 = big_docx.execute_query(&q_math);
        q_bitchunk_us.push(t1.elapsed().as_micros());
        assert_eq!(r0.hits.len(), 4);
        assert_eq!(r2.hits.len(), 4);
        last_explain = Some(r2.explain);
    }
    let (qf_med, qf_lo, qf_hi) = median_u128(q_full2_us);
    let (qz_med, qz_lo, qz_hi) = median_u128(q_zone_us);
    let (qb_med, qb_lo, qb_hi) = median_u128(q_bitchunk_us);
    let exp = last_explain.unwrap();
    println!(
        "BENCH_PHASE4_QUERY_8000B: full_scan_median={}us ({}..{}us), zonemap_bloom_median={}us ({}..{}us, {:.2}x), bitchunk64_join_median={}us ({}..{}us, {:.2}x), access_path={:?}, candidates_checked={}/8000",
        qf_med,
        qf_lo,
        qf_hi,
        qz_med,
        qz_lo,
        qz_hi,
        (qf_med as f64) / (qz_med.max(1) as f64),
        qb_med,
        qb_lo,
        qb_hi,
        (qf_med as f64) / (qb_med.max(1) as f64),
        exp.access_path,
        exp.blocks_considered
    );

    let mut showcase = build_phase4_showcase_docx();
    let saved_docx = showcase.save_bytes().expect("save Phase 4 showcase .docx");
    let report = Docx::validate_bytes(&saved_docx);
    assert!(
        report.is_word_editable_clean(),
        "Phase 4 showcase conformance findings: {:?}",
        report.findings
    );
    if let Some(parent) = std::path::Path::new(&out_docx).parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&out_docx, &saved_docx).expect("write showcase .docx");

    let mut layout_ms_runs = Vec::with_capacity(5);
    let mut render_cold_ms_runs = Vec::with_capacity(5);
    let mut render_warm_ms_runs = Vec::with_capacity(5);
    let mut laid_final = None;
    for _ in 0..5 {
        let tl = Instant::now();
        let laid = showcase
            .layout(&fonts, MarkupViewMode::AllMarkup)
            .expect("showcase layout");
        layout_ms_runs.push(tl.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(laid.pages.len(), 1);

        let mut renderer = PagePixelRenderer::new();
        let tr_cold = Instant::now();
        let pix_cold = renderer.render_page(&laid.pages[0], 150, &fonts);
        render_cold_ms_runs.push(tr_cold.elapsed().as_secs_f64() * 1000.0);
        assert_eq!((pix_cold.width, pix_cold.height), (1240, 1754));

        let tr_warm = Instant::now();
        let pix_warm = renderer.render_page(&laid.pages[0], 150, &fonts);
        render_warm_ms_runs.push(tr_warm.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(pix_cold.pixels.len(), pix_warm.pixels.len());

        laid_final = Some(laid);
    }
    let (lay_med, lay_lo, lay_hi) = median_f64(layout_ms_runs);
    let (rc_med, rc_lo, rc_hi) = median_f64(render_cold_ms_runs);
    let (rw_med, rw_lo, rw_hi) = median_f64(render_warm_ms_runs);

    let laid = laid_final.unwrap();
    let page0 = &laid.pages[0];
    let hit_idx = PageHitIndex::build(page0);

    let mut page_queries = Vec::with_capacity(20_000);
    for _ in 0..20_000 {
        let xt = Twip((rng.next_u32() % (page0.width_twip.0 as u32)) as i32);
        let yt = Twip((rng.next_u32() % (page0.height_twip.0 as u32)) as i32);
        page_queries.push((xt, yt));
    }
    let mut omath_hits = 0usize;
    let mut txbx_hits = 0usize;
    let mut table_hits = 0usize;
    for &(xt, yt) in &page_queries {
        let h_lin = hit_test_page_linear_baseline(page0, xt, yt).unwrap();
        let h_bit = hit_idx.hit_test_twip(page0, xt, yt).unwrap();
        assert_eq!(
            (h_lin.block_index, h_lin.container, h_lin.utf8_offset),
            (h_bit.block_index, h_bit.container, h_bit.utf8_offset),
            "unified Phase 4 page hit mismatch at ({:?}, {:?})",
            xt,
            yt
        );
        if h_bit.container.is_omath_atom() {
            omath_hits += 1;
        } else if h_bit.container.is_textbox() {
            txbx_hits += 1;
        } else if h_bit.container.is_table_cell() {
            table_hits += 1;
        }
    }

    let mut u_lin_us = Vec::with_capacity(5);
    let mut u_bit_us = Vec::with_capacity(5);
    for _ in 0..5 {
        let t0 = Instant::now();
        let mut s0 = 0usize;
        for &(xt, yt) in black_box(&page_queries) {
            let h = hit_test_page_linear_baseline(page0, xt, yt).unwrap();
            s0 = s0.wrapping_add((h.container.0 as usize) ^ h.utf8_offset);
        }
        u_lin_us.push(t0.elapsed().as_micros());

        let t1 = Instant::now();
        let mut s1 = 0usize;
        for &(xt, yt) in black_box(&page_queries) {
            let h = hit_idx.hit_test_twip(page0, xt, yt).unwrap();
            s1 = s1.wrapping_add((h.container.0 as usize) ^ h.utf8_offset);
        }
        u_bit_us.push(t1.elapsed().as_micros());
        assert_eq!(s0, s1);
    }
    let (ulin_med, ulin_lo, ulin_hi) = median_u128(u_lin_us);
    let (ubit_med, ubit_lo, ubit_hi) = median_u128(u_bit_us);
    println!(
        "BENCH_UNIFIED_PAGE_HITTEST_20K: lines={}, shapes={}, math_boxes={}, hits(txbx={},omath={},tbl={}), linear_median={}us ({}..{}us), bitboard64_median={}us ({}..{}us), speedup={:.2}x",
        page0.placed_lines.len(),
        page0.placed_shapes.len(),
        page0.placed_math_boxes.len(),
        txbx_hits,
        omath_hits,
        table_hits,
        ulin_med,
        ulin_lo,
        ulin_hi,
        ubit_med,
        ubit_lo,
        ubit_hi,
        (ulin_med as f64) / (ubit_med.max(1) as f64)
    );
    println!(
        "BENCH_PHASE4_E2E_150DPI: layout_median={:.2}ms ({:.2}..{:.2}ms), render_cold_median={:.2}ms ({:.2}..{:.2}ms), render_warm_cache_median={:.2}ms ({:.2}..{:.2}ms)",
        lay_med, lay_lo, lay_hi, rc_med, rc_lo, rc_hi, rw_med, rw_lo, rw_hi
    );

    let mut overlay = PageEditorOverlay::default();

    if let Some(tb_line) = page0
        .placed_lines
        .iter()
        .find(|pl| pl.container.textbox_coords() == Some((403, 1, 2)))
    {
        let probe_x = tb_line.origin_x + tb_line.line.x_twip + Twip(240);
        let probe_y = tb_line.y_top + Twip(tb_line.line.height_twip.0 / 2);
        let px_x = (probe_x.0 as f64) * 150.0 / 1440.0;
        let px_y = (probe_y.0 as f64) * 150.0 / 1440.0;
        let h = hit_idx.hit_test_pixel(page0, px_x, px_y, 150).unwrap();
        let (sid, pidx, depth) = h.container.textbox_coords().expect("expected textbox hit");
        overlay.hit_probes.push(HitProbeOverlay {
            x_twip: probe_x,
            y_twip: probe_y,
            label: format!("Txbx(id={sid},p{pidx},d{depth})->off={}", h.utf8_offset),
            color_hex: "047857".to_string(),
        });
    }

    if let Some(banner_scene_ref) = page0.placed_shapes.get(1) {
        if let Some(rot_shape) = banner_scene_ref
            .scene
            .shapes
            .iter()
            .find(|s| s.shape_id == 452)
        {
            let cx = banner_scene_ref.origin_x
                + Twip((rot_shape.bounds.min_x.0 + rot_shape.bounds.max_x.0) / 2);
            let cy = banner_scene_ref.origin_y
                + Twip((rot_shape.bounds.min_y.0 + rot_shape.bounds.max_y.0) / 2);
            let px_x = (cx.0 as f64) * 150.0 / 1440.0;
            let px_y = (cy.0 as f64) * 150.0 / 1440.0;
            let sh_hit = hit_idx
                .hit_test_shape_pixel(page0, px_x, px_y, 150)
                .expect("expected rotated vector shape hit");
            overlay.hit_probes.push(HitProbeOverlay {
                x_twip: cx,
                y_twip: cy,
                label: format!(
                    "VecShape(id={},d{}) +8deg",
                    sh_hit.shape_id, sh_hit.group_depth
                ),
                color_hex: "BE185D".to_string(),
            });
        }
    }

    if let Some(mb0) = page0.placed_math_boxes.first() {
        if let Some(rad_atom) = mb0
            .math
            .hit_atoms
            .iter()
            .find(|a| a.role == MathAtomRole::Radicand)
        {
            let probe_x =
                mb0.origin_x + Twip((rad_atom.bounds.min_x.0 + rad_atom.bounds.max_x.0) / 2);
            let probe_y =
                mb0.top_y() + Twip((rad_atom.bounds.min_y.0 + rad_atom.bounds.max_y.0) / 2);
            let px_x = (probe_x.0 as f64) * 150.0 / 1440.0;
            let px_y = (probe_y.0 as f64) * 150.0 / 1440.0;
            let mh = hit_idx.hit_test_pixel(page0, px_x, px_y, 150).unwrap();
            let (eq_i, _, role) = mh.container.omath_coords().expect("expected oMath hit");
            overlay.hit_probes.push(HitProbeOverlay {
                x_twip: probe_x,
                y_twip: probe_y,
                label: format!("oMath(eq{eq_i},{})->off={}", role.label(), mh.utf8_offset),
                color_hex: "7C3AED".to_string(),
            });
        }
    }

    if let Some(mb1) = page0.placed_math_boxes.get(1) {
        if let Some(lim_atom) = mb1
            .math
            .hit_atoms
            .iter()
            .find(|a| a.role == MathAtomRole::LimitUpper)
        {
            let probe_x =
                mb1.origin_x + Twip((lim_atom.bounds.min_x.0 + lim_atom.bounds.max_x.0) / 2);
            let probe_y =
                mb1.top_y() + Twip((lim_atom.bounds.min_y.0 + lim_atom.bounds.max_y.0) / 2);
            let px_x = (probe_x.0 as f64) * 150.0 / 1440.0;
            let px_y = (probe_y.0 as f64) * 150.0 / 1440.0;
            let mh = hit_idx.hit_test_pixel(page0, px_x, px_y, 150).unwrap();
            let (eq_i, _, role) = mh
                .container
                .omath_coords()
                .expect("expected oMath limit hit");
            overlay.hit_probes.push(HitProbeOverlay {
                x_twip: probe_x,
                y_twip: probe_y,
                label: format!("oMath(eq{eq_i},{})->off={}", role.label(), mh.utf8_offset),
                color_hex: "D97706".to_string(),
            });
        }
    }

    assert_eq!(
        overlay.hit_probes.len(),
        4,
        "expected all 4 live Phase 4 hit probes to resolve"
    );

    let mut renderer = PagePixelRenderer::new();
    let pixmap = renderer.render_page_with_overlay(page0, 150, &fonts, &overlay);
    let png_bytes = pixmap.encode_png().expect("encode 150-DPI PNG");
    if let Some(parent) = std::path::Path::new(&out_png).parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&out_png, &png_bytes).expect("write showcase PNG");
    println!(
        "PHASE4_SHOWCASE_EXPORTED: png={} ({}x{}px, {} bytes), docx={} ({} bytes), glyph_cache(hits={},misses={})",
        out_png,
        pixmap.width,
        pixmap.height,
        png_bytes.len(),
        out_docx,
        saved_docx.len(),
        renderer.glyph_cache_hits,
        renderer.glyph_cache_misses
    );
}
