// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{ValidationReport, WordConformanceTier};
use docx4_xml::XmlElement;
use std::collections::BTreeSet;

#[rustfmt::skip]
pub fn is_known_dml_local_name(name: &str) -> bool {
    matches!(
        name,
        "AlternateContent"
            | "accent1"
            | "accent2"
            | "accent3"
            | "accent4"
            | "accent5"
            | "accent6"
            | "align"
            | "alpha"
            | "anchor"
            | "arcTo"
            | "areaChart"
            | "auto"
            | "autoTitleDeleted"
            | "autoUpdate"
            | "avLst"
            | "axId"
            | "axPos"
            | "axis"
            | "axisTitle"
            | "barChart"
            | "barDir"
            | "baseTimeUnit"
            | "bevel"
            | "bevelT"
            | "bgFillStyleLst"
            | "blip"
            | "blipFill"
            | "bodyPr"
            | "cNvGraphicFramePr"
            | "cNvGrpSpPr"
            | "cNvPicPr"
            | "cNvPr"
            | "cNvSpPr"
            | "camera"
            | "cat"
            | "catAx"
            | "catScaling"
            | "categoryAxis"
            | "chExt"
            | "chOff"
            | "chart"
            | "chartArea"
            | "chartData"
            | "chartSpace"
            | "chartStyle"
            | "close"
            | "clrMapOvr"
            | "clrScheme"
            | "colorStyle"
            | "colorsDef"
            | "creationId"
            | "crossAx"
            | "crossBetween"
            | "crosses"
            | "cs"
            | "cubicBezTo"
            | "custDash"
            | "custGeom"
            | "cxn"
            | "cxnLst"
            | "dLbls"
            | "data"
            | "dataId"
            | "dataLabel"
            | "dataLabelCallout"
            | "dataLabels"
            | "dataModel"
            | "dataPoint"
            | "dataPoint3D"
            | "dataPointLine"
            | "dataPointMarker"
            | "dataPointMarkerLayout"
            | "dataPointWireframe"
            | "dataTable"
            | "date1904"
            | "dateAx"
            | "defRPr"
            | "delete"
            | "dispBlanksAs"
            | "dk1"
            | "dk2"
            | "docPr"
            | "doughnutChart"
            | "downBar"
            | "dropLine"
            | "ea"
            | "effectExtent"
            | "effectLst"
            | "effectRef"
            | "effectStyle"
            | "effectStyleLst"
            | "endParaRPr"
            | "errorBar"
            | "ext"
            | "extLst"
            | "extent"
            | "externalData"
            | "extraClrSchemeLst"
            | "f"
            | "fillRect"
            | "fillRef"
            | "fillStyleLst"
            | "fillToRect"
            | "floor"
            | "fmtScheme"
            | "folHlink"
            | "font"
            | "fontRef"
            | "fontScheme"
            | "formatCode"
            | "gapWidth"
            | "gd"
            | "glow"
            | "gradFill"
            | "graphic"
            | "graphicData"
            | "graphicFrameLocks"
            | "gridlineMajor"
            | "gridlineMinor"
            | "grouping"
            | "grpFill"
            | "grpSpPr"
            | "gs"
            | "gsLst"
            | "headEnd"
            | "hiLoLine"
            | "hiLowLines"
            | "hlink"
            | "hlinkClick"
            | "hslClr"
            | "idx"
            | "inline"
            | "innerShdw"
            | "invertIfNegative"
            | "lang"
            | "latin"
            | "layout"
            | "layoutDef"
            | "layoutPr"
            | "lblAlgn"
            | "lblOffset"
            | "leaderLine"
            | "legend"
            | "legendPos"
            | "lightRig"
            | "lin"
            | "lineChart"
            | "lineTo"
            | "linkedTxbx"
            | "ln"
            | "lnDef"
            | "lnRef"
            | "lnStyleLst"
            | "lnTo"
            | "lstStyle"
            | "lt1"
            | "lt2"
            | "lumMod"
            | "lumOff"
            | "lvl"
            | "majorFont"
            | "majorGridlines"
            | "majorTickMark"
            | "marker"
            | "minorFont"
            | "minorTickMark"
            | "miter"
            | "model3d"
            | "moveTo"
            | "noAutofit"
            | "noFill"
            | "noMultiLvlLbl"
            | "normAutofit"
            | "numCache"
            | "numDim"
            | "numFmt"
            | "numRef"
            | "nvPicPr"
            | "objectDefaults"
            | "off"
            | "order"
            | "orientation"
            | "outerShdw"
            | "overlap"
            | "overlay"
            | "p"
            | "pPr"
            | "path"
            | "pathLst"
            | "pattFill"
            | "pctPosHOffset"
            | "pic"
            | "picLocks"
            | "pieChart"
            | "plotArea"
            | "plotArea3D"
            | "plotAreaRegion"
            | "plotVisOnly"
            | "posOffset"
            | "positionH"
            | "positionV"
            | "prstClr"
            | "prstDash"
            | "prstGeom"
            | "prstTxWarp"
            | "pt"
            | "ptCount"
            | "ptLst"
            | "quadBezTo"
            | "r"
            | "rPr"
            | "radarChart"
            | "radarStyle"
            | "reflection"
            | "relIds"
            | "rich"
            | "rot"
            | "round"
            | "roundedCorners"
            | "satMod"
            | "satOff"
            | "scaling"
            | "scatterChart"
            | "scene3d"
            | "schemeClr"
            | "scrgbClr"
            | "ser"
            | "series"
            | "seriesAxis"
            | "seriesLine"
            | "shade"
            | "showBubbleSize"
            | "showCatName"
            | "showDLblsOverMax"
            | "showLegendKey"
            | "showPercent"
            | "showSerName"
            | "showVal"
            | "simplePos"
            | "size"
            | "sizeRelH"
            | "sizeRelV"
            | "smooth"
            | "softEdge"
            | "solidFill"
            | "sp3d"
            | "spAutoFit"
            | "spDef"
            | "spPr"
            | "srcRect"
            | "srgbClr"
            | "start"
            | "statistics"
            | "stockChart"
            | "strCache"
            | "strDim"
            | "strRef"
            | "stretch"
            | "style"
            | "styleClr"
            | "styleDef"
            | "svgBlip"
            | "symbol"
            | "sysClr"
            | "t"
            | "tailEnd"
            | "theme"
            | "themeElements"
            | "themeFamily"
            | "tickLabels"
            | "tickLblPos"
            | "tile"
            | "tint"
            | "title"
            | "trendline"
            | "trendlineLabel"
            | "tx"
            | "txData"
            | "txPr"
            | "txbx"
            | "txbxContent"
            | "uniqueId"
            | "upBar"
            | "v"
            | "val"
            | "valAx"
            | "valScaling"
            | "valueAxis"
            | "variation"
            | "varyColors"
            | "visibility"
            | "wall"
            | "wgp"
            | "wrapNone"
            | "wrapPolygon"
            | "wrapSquare"
            | "wrapThrough"
            | "wrapTight"
            | "wrapTopAndBottom"
            | "wsp"
            | "xVal"
            | "xfrm"
            | "yVal"
    )
}

pub fn is_known_omml_local_name(name: &str) -> bool {
    matches!(
        name,
        "acc"
            | "accPr"
            | "argPr"
            | "bar"
            | "barPr"
            | "begChr"
            | "borderBox"
            | "borderBoxPr"
            | "box"
            | "boxPr"
            | "brkBin"
            | "brkBinSub"
            | "chr"
            | "ctrlPr"
            | "d"
            | "dPr"
            | "defJc"
            | "deg"
            | "degHide"
            | "den"
            | "dispDef"
            | "e"
            | "endChr"
            | "eqArr"
            | "eqArrPr"
            | "f"
            | "fName"
            | "fPr"
            | "func"
            | "funcPr"
            | "groupChr"
            | "groupChrPr"
            | "grow"
            | "intLim"
            | "jc"
            | "lMargin"
            | "lim"
            | "limLow"
            | "limLowPr"
            | "limUpp"
            | "limUppPr"
            | "m"
            | "mPr"
            | "mathFont"
            | "mathPr"
            | "mc"
            | "mcPr"
            | "mcs"
            | "mr"
            | "nary"
            | "naryLim"
            | "naryPr"
            | "num"
            | "oMath"
            | "oMathPara"
            | "oMathParaPr"
            | "phant"
            | "phantPr"
            | "plcHide"
            | "pos"
            | "r"
            | "rMargin"
            | "rPr"
            | "rad"
            | "radPr"
            | "sPre"
            | "sPrePr"
            | "sSub"
            | "sSubPr"
            | "sSubSup"
            | "sSubSupPr"
            | "sSup"
            | "sSupPr"
            | "scr"
            | "sepChr"
            | "smallFrac"
            | "sty"
            | "sub"
            | "subHide"
            | "sup"
            | "supHide"
            | "t"
            | "type"
            | "wrapIndent"
            | "wrapRight"
    )
}

#[rustfmt::skip]
pub fn empirical_dml_children(parent: &str) -> Option<&'static [&'static str]> {
    match parent {
        "accent1" => Some(&["srgbClr"]),
        "accent2" => Some(&["srgbClr"]),
        "accent3" => Some(&["srgbClr"]),
        "accent4" => Some(&["srgbClr"]),
        "accent5" => Some(&["srgbClr"]),
        "accent6" => Some(&["srgbClr"]),
        "anchor" => Some(&[ "AlternateContent", "cNvGraphicFramePr", "docPr", "effectExtent", "extent", "graphic", "positionH", "positionV", "simplePos", "sizeRelH", "sizeRelV", "wrapNone", "wrapSquare", ]),
        "axis" => Some(&["catScaling", "majorGridlines", "tickLabels", "valScaling"]),
        "axisTitle" => Some(&["defRPr", "effectRef", "fillRef", "fontRef", "lnRef"]),
        "barChart" => Some(&[ "axId", "barDir", "dLbls", "gapWidth", "grouping", "overlap", "ser", "varyColors", ]),
        "bgFillStyleLst" => Some(&["gradFill", "solidFill"]),
        "blipFill" => Some(&["blip", "srcRect", "stretch"]),
        "bodyPr" => Some(&["spAutoFit"]),
        "cNvGraphicFramePr" => Some(&["graphicFrameLocks"]),
        "cNvPicPr" => Some(&["picLocks"]),
        "camera" => Some(&["rot"]),
        "cat" => Some(&["numRef", "strRef"]),
        "catAx" => Some(&[ "auto", "axId", "axPos", "crossAx", "crosses", "delete", "lblAlgn", "lblOffset", "majorTickMark", "minorTickMark", "noMultiLvlLbl", "numFmt", "scaling", "spPr", "tickLblPos", "txPr", ]),
        "categoryAxis" => Some(&[ "bodyPr", "defRPr", "effectRef", "fillRef", "fontRef", "lnRef", "spPr", ]),
        "chart" => Some(&[ "autoTitleDeleted", "dispBlanksAs", "legend", "plotArea", "plotVisOnly", "showDLblsOverMax", "title", ]),
        "chartArea" => Some(&["defRPr", "effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "chartData" => Some(&["data", "externalData"]),
        "chartSpace" => Some(&[ "AlternateContent", "chart", "chartData", "clrMapOvr", "date1904", "externalData", "lang", "roundedCorners", "spPr", "txPr", ]),
        "chartStyle" => Some(&[ "axisTitle", "categoryAxis", "chartArea", "dataLabel", "dataLabelCallout", "dataPoint", "dataPoint3D", "dataPointLine", "dataPointMarker", "dataPointMarkerLayout", "dataPointWireframe", "dataTable", "downBar", "dropLine", "errorBar", "floor", "gridlineMajor", "gridlineMinor", "hiLoLine", "leaderLine", "legend", "plotArea", "plotArea3D", "seriesAxis", "seriesLine", "title", "trendline", "trendlineLabel", "upBar", "valueAxis", "wall", ]),
        "clrScheme" => Some(&[
            "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "dk1", "dk2",
            "folHlink", "hlink", "lt1", "lt2",
        ]),
        "colorStyle" => Some(&["schemeClr", "variation"]),
        "dLbls" => Some(&[ "showBubbleSize", "showCatName", "showLegendKey", "showPercent", "showSerName", "showVal", ]),
        "data" => Some(&["numDim", "strDim"]),
        "dataLabel" => Some(&[ "bodyPr", "defRPr", "effectRef", "fillRef", "fontRef", "lnRef", ]),
        "dataLabelCallout" => Some(&[ "bodyPr", "defRPr", "effectRef", "fillRef", "fontRef", "lnRef", "spPr", ]),
        "dataLabels" => Some(&["visibility"]),
        "dataPoint" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "dataPoint3D" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "dataPointLine" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "dataPointMarker" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "dataPointWireframe" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "dataTable" => Some(&["defRPr", "effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "dateAx" => Some(&[ "auto", "axId", "axPos", "baseTimeUnit", "crossAx", "crosses", "delete", "lblOffset", "majorTickMark", "minorTickMark", "numFmt", "scaling", "spPr", "tickLblPos", "txPr", ]),
        "defRPr" => Some(&["cs", "ea", "latin", "solidFill"]),
        "dk1" => Some(&["srgbClr", "sysClr"]),
        "dk2" => Some(&["srgbClr"]),
        "docPr" => Some(&["extLst", "hlinkClick"]),
        "downBar" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "dropLine" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "effectLst" => Some(&["outerShdw"]),
        "effectRef" => Some(&["schemeClr", "scrgbClr"]),
        "effectStyle" => Some(&["effectLst", "scene3d", "sp3d"]),
        "effectStyleLst" => Some(&["effectStyle"]),
        "errorBar" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "ext" => Some(&["creationId", "themeFamily", "uniqueId"]),
        "extLst" => Some(&["ext"]),
        "externalData" => Some(&["autoUpdate"]),
        "fillRef" => Some(&["schemeClr", "scrgbClr", "styleClr"]),
        "fillStyleLst" => Some(&["gradFill", "solidFill"]),
        "floor" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "fmtScheme" => Some(&[ "bgFillStyleLst", "effectStyleLst", "fillStyleLst", "lnStyleLst", ]),
        "folHlink" => Some(&["srgbClr"]),
        "fontRef" => Some(&["schemeClr"]),
        "fontScheme" => Some(&["majorFont", "minorFont"]),
        "gradFill" => Some(&["gsLst", "lin", "path"]),
        "graphic" => Some(&["graphicData"]),
        "graphicData" => Some(&["chart", "pic", "wgp", "wsp"]),
        "gridlineMajor" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "gridlineMinor" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "gs" => Some(&["schemeClr"]),
        "gsLst" => Some(&["gs"]),
        "hiLoLine" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "hiLowLines" => Some(&["spPr"]),
        "hlink" => Some(&["srgbClr"]),
        "inline" => Some(&[ "cNvGraphicFramePr", "docPr", "effectExtent", "extent", "graphic", ]),
        "layoutPr" => Some(&["statistics", "visibility"]),
        "leaderLine" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "legend" => Some(&[ "defRPr", "effectRef", "fillRef", "fontRef", "legendPos", "lnRef", "overlay", "spPr", "txPr", ]),
        "lightRig" => Some(&["rot"]),
        "lineChart" => Some(&["axId", "dLbls", "grouping", "ser", "smooth", "varyColors"]),
        "ln" => Some(&[ "headEnd", "miter", "noFill", "prstDash", "round", "solidFill", "tailEnd", ]),
        "lnDef" => Some(&["bodyPr", "lstStyle", "spPr", "style"]),
        "lnRef" => Some(&["schemeClr", "scrgbClr", "styleClr"]),
        "lnStyleLst" => Some(&["ln"]),
        "lt1" => Some(&["srgbClr", "sysClr"]),
        "lt2" => Some(&["srgbClr"]),
        "lvl" => Some(&["pt"]),
        "majorFont" => Some(&["cs", "ea", "font", "latin"]),
        "majorGridlines" => Some(&["spPr"]),
        "marker" => Some(&["size", "spPr", "symbol"]),
        "minorFont" => Some(&["cs", "ea", "font", "latin"]),
        "numCache" => Some(&["formatCode", "pt", "ptCount"]),
        "numDim" => Some(&["f", "lvl"]),
        "numRef" => Some(&["f", "numCache"]),
        "nvPicPr" => Some(&["cNvPicPr", "cNvPr"]),
        "objectDefaults" => Some(&["lnDef", "spDef"]),
        "outerShdw" => Some(&["srgbClr"]),
        "p" => Some(&["endParaRPr", "pPr", "r"]),
        "pPr" => Some(&["defRPr"]),
        "path" => Some(&["fillToRect"]),
        "pic" => Some(&["blipFill", "nvPicPr", "spPr"]),
        "plotArea" => Some(&[ "axis", "barChart", "catAx", "dateAx", "effectRef", "fillRef", "fontRef", "layout", "lineChart", "lnRef", "plotAreaRegion", "radarChart", "spPr", "stockChart", "valAx", ]),
        "plotArea3D" => Some(&["effectRef", "fillRef", "fontRef", "lnRef"]),
        "plotAreaRegion" => Some(&["series"]),
        "positionH" => Some(&["pctPosHOffset", "posOffset"]),
        "positionV" => Some(&["align", "posOffset"]),
        "prstGeom" => Some(&["avLst"]),
        "prstTxWarp" => Some(&["avLst"]),
        "pt" => Some(&["v"]),
        "r" => Some(&["rPr", "t"]),
        "radarChart" => Some(&["axId", "dLbls", "radarStyle", "ser", "varyColors"]),
        "rich" => Some(&["bodyPr", "lstStyle", "p"]),
        "scaling" => Some(&["orientation"]),
        "scene3d" => Some(&["camera", "lightRig"]),
        "schemeClr" => Some(&["lumMod", "lumOff", "satMod", "shade", "tint"]),
        "ser" => Some(&[ "cat", "extLst", "idx", "invertIfNegative", "marker", "order", "smooth", "spPr", "tx", "val", ]),
        "series" => Some(&["dataId", "dataLabels", "layoutPr", "tx"]),
        "seriesAxis" => Some(&[ "bodyPr", "defRPr", "effectRef", "fillRef", "fontRef", "lnRef", "spPr", ]),
        "seriesLine" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "solidFill" => Some(&["schemeClr", "srgbClr"]),
        "sp3d" => Some(&["bevelT"]),
        "spDef" => Some(&["bodyPr", "lstStyle", "spPr", "style"]),
        "spPr" => Some(&["effectLst", "ln", "noFill", "prstGeom", "solidFill", "xfrm"]),
        "srgbClr" => Some(&["alpha"]),
        "stockChart" => Some(&["axId", "dLbls", "hiLowLines", "ser"]),
        "strCache" => Some(&["pt", "ptCount"]),
        "strDim" => Some(&["f", "lvl"]),
        "strRef" => Some(&["f", "strCache"]),
        "stretch" => Some(&["fillRect"]),
        "style" => Some(&["effectRef", "fillRef", "fontRef", "lnRef"]),
        "theme" => Some(&[ "extLst", "extraClrSchemeLst", "objectDefaults", "themeElements", ]),
        "themeElements" => Some(&["clrScheme", "fmtScheme", "fontScheme"]),
        "title" => Some(&[ "bodyPr", "defRPr", "effectRef", "fillRef", "fontRef", "lnRef", "overlay", "spPr", "tx", "txPr", ]),
        "trendline" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "trendlineLabel" => Some(&["defRPr", "effectRef", "fillRef", "fontRef", "lnRef"]),
        "tx" => Some(&["rich", "strRef", "txData"]),
        "txData" => Some(&["f", "v"]),
        "txPr" => Some(&["bodyPr", "lstStyle", "p"]),
        "upBar" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "val" => Some(&["numRef"]),
        "valAx" => Some(&[ "axId", "axPos", "crossAx", "crossBetween", "crosses", "delete", "majorGridlines", "majorTickMark", "minorTickMark", "numFmt", "scaling", "spPr", "tickLblPos", "txPr", ]),
        "valueAxis" => Some(&[ "bodyPr", "defRPr", "effectRef", "fillRef", "fontRef", "lnRef", ]),
        "variation" => Some(&["lumMod", "lumOff"]),
        "wall" => Some(&["effectRef", "fillRef", "fontRef", "lnRef", "spPr"]),
        "xfrm" => Some(&["chExt", "chOff", "ext", "off"]),
        _ => None,
    }
}

pub fn empirical_omml_children(parent: &str) -> Option<&'static [&'static str]> {
    match parent {
        "mathPr" => Some(&[
            "brkBin",
            "brkBinSub",
            "defJc",
            "dispDef",
            "intLim",
            "lMargin",
            "mathFont",
            "naryLim",
            "rMargin",
            "smallFrac",
            "wrapIndent",
            "wrapRight",
        ]),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DmlOmmlAuditStats {
    pub drawing_nodes: usize,
    pub math_nodes: usize,
    pub chart_series_checked: usize,
    pub smartart_edges_checked: usize,
    pub fractional_coords: usize,
    pub negative_extents: usize,
    pub malformed_math_constructs: usize,
}

pub fn audit_dml_and_omml_tree(
    root: &XmlElement,
    part_name: &str,
    strict_schema_mode: bool,
    emit_empirical_fractional: bool,
    rep: &mut ValidationReport,
) -> DmlOmmlAuditStats {
    let mut stats = DmlOmmlAuditStats::default();
    let mut stack: Vec<(&XmlElement, bool)> = vec![(root, false)];

    while let Some((el, in_fallback)) = stack.pop() {
        if el.qname == "mc:AlternateContent" {
            let mut choice_taken = false;
            let fwd: Vec<&XmlElement> = el.child_elements().collect();
            let mut tagged = Vec::with_capacity(fwd.len());
            for c in fwd {
                if c.qname == "mc:Choice" {
                    let req = c.attr("Requires").unwrap_or("");
                    let supported = req.split_whitespace().all(|p| {
                        matches!(
                            p,
                            "wps"
                                | "wpg"
                                | "wpi"
                                | "wpc"
                                | "w14"
                                | "w15"
                                | "w16"
                                | "w16cid"
                                | "w16cex"
                                | "wp14"
                                | "v"
                                | "asvg"
                                | "am3d"
                        )
                    });
                    if !choice_taken && supported {
                        choice_taken = true;
                        tagged.push((c, in_fallback));
                    } else {
                        tagged.push((c, true));
                    }
                } else if c.qname == "mc:Fallback" {
                    tagged.push((c, in_fallback || choice_taken));
                } else {
                    tagged.push((c, in_fallback));
                }
            }
            for item in tagged.into_iter().rev() {
                stack.push(item);
            }
            continue;
        }

        let pfx = el.qname.split_once(':').map(|x| x.0).unwrap_or("");
        let local = el.local_name();

        if matches!(
            pfx,
            "wp" | "a" | "pic" | "c" | "dgm" | "wps" | "wpg" | "wpc" | "asvg" | "am3d"
        ) {
            stats.drawing_nodes += 1;
            audit_single_dml_node(
                el,
                pfx,
                local,
                part_name,
                in_fallback,
                strict_schema_mode,
                emit_empirical_fractional,
                &mut stats,
                rep,
            );
        } else if pfx == "m" {
            stats.math_nodes += 1;
            audit_single_omml_node(el, local, part_name, strict_schema_mode, &mut stats, rep);
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for ch in children.into_iter().rev() {
            stack.push((ch, in_fallback));
        }
    }

    stats
}

#[allow(clippy::too_many_arguments)]
fn audit_single_dml_node(
    el: &XmlElement,
    pfx: &str,
    local: &str,
    part_name: &str,
    in_fallback: bool,
    strict_schema_mode: bool,
    emit_empirical_fractional: bool,
    stats: &mut DmlOmmlAuditStats,
    rep: &mut ValidationReport,
) {
    if matches!(
        local,
        "pt" | "arcTo" | "off" | "ext" | "extent" | "posOffset" | "chOff" | "chExt"
    ) {
        for (ak, av) in &el.attrs {
            let al = ak.split_once(':').map(|x| x.1).unwrap_or(ak.as_str());
            if matches!(al, "x" | "y" | "cx" | "cy" | "wR" | "hR") {
                if av.contains('.') && av.parse::<f64>().is_ok() {
                    stats.fractional_coords += 1;
                    if emit_empirical_fractional {
                        let tier = if in_fallback {
                            WordConformanceTier::Warning
                        } else {
                            WordConformanceTier::EditRefusedCorrupt
                        };
                        rep.push(
                            "DML_FRACTIONAL_COORD",
                            tier,
                            Some(part_name.to_string()),
                            format!("fractional DrawingML coordinate {}='{}'", ak, av),
                        );
                    }
                } else if matches!(al, "cx" | "cy") {
                    if let Ok(v) = av.parse::<i64>() {
                        if v < 0 {
                            stats.negative_extents += 1;
                            let tier = if in_fallback {
                                WordConformanceTier::Warning
                            } else {
                                WordConformanceTier::EditRefusedCorrupt
                            };
                            rep.push(
                                "DML_NEGATIVE_EXTENT",
                                tier,
                                Some(part_name.to_string()),
                                format!("negative DrawingML extent {}='{}'", ak, av),
                            );
                        }
                    }
                }
            }
        }
    }

    if local == "xfrm" {
        for (ak, av) in &el.attrs {
            if ak == "rot" && av.parse::<i64>().is_err() && strict_schema_mode {
                rep.push(
                    "DML_INVALID_ROTATION",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!("invalid 60000th-degree rotation rot='{}'", av),
                );
            }
        }
    }

    if local == "srgbClr" {
        if let Some(val) = el.attr("val") {
            if (val.len() != 6 || !val.bytes().all(|b| b.is_ascii_hexdigit())) && strict_schema_mode
            {
                rep.push(
                    "DML_INVALID_SRGB",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!("invalid a:srgbClr val='{}'", val),
                );
            }
        }
    }

    if pfx == "c" && local == "ser" {
        stats.chart_series_checked += 1;
        let cat_pts = count_chart_cache_points(el, "cat");
        let val_pts = count_chart_cache_points(el, "val");
        if let (Some(cp), Some(vp)) = (cat_pts, val_pts) {
            if cp != vp && cp > 0 && vp > 0 && strict_schema_mode {
                rep.push(
                    "CHART_SERIES_CACHE_MISMATCH",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!("chart series cat ptCount ({}) != val ptCount ({})", cp, vp),
                );
            }
        }
    }

    if pfx == "dgm" && local == "dataModel" {
        let mut model_ids = BTreeSet::new();
        for ch in el.child_elements() {
            if ch.local_name() == "ptLst" {
                for pt in ch.child_elements() {
                    if pt.local_name() == "pt" {
                        if let Some(mid) = pt.attr("modelId") {
                            model_ids.insert(mid.to_string());
                        }
                    }
                }
            }
        }
        for ch in el.child_elements() {
            if ch.local_name() == "cxnLst" {
                for cxn in ch.child_elements() {
                    if cxn.local_name() == "cxn" {
                        stats.smartart_edges_checked += 1;
                        for attr_key in ["srcId", "destId"] {
                            if let Some(endpoint) = cxn.attr(attr_key) {
                                if !model_ids.is_empty() && !model_ids.contains(endpoint) {
                                    rep.push(
                                        "SMARTART_DANGLING_CXN_NODE",
                                        WordConformanceTier::ContentLoss,
                                        Some(part_name.to_string()),
                                        format!(
                                            "dgm:cxn @{}='{}' missing from dgm:ptLst",
                                            attr_key, endpoint
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn count_chart_cache_points(ser: &XmlElement, dim_local: &str) -> Option<usize> {
    let dim = ser.child_elements().find(|c| c.local_name() == dim_local)?;
    for r in dim.child_elements() {
        for cache in r.child_elements() {
            if matches!(cache.local_name(), "strCache" | "numCache") {
                for pc in cache.child_elements() {
                    if pc.local_name() == "ptCount" {
                        if let Some(v) = pc.attr("val").and_then(|s| s.parse::<usize>().ok()) {
                            return Some(v);
                        }
                    }
                }
            }
        }
    }
    None
}

fn audit_single_omml_node(
    el: &XmlElement,
    local: &str,
    part_name: &str,
    strict_schema_mode: bool,
    stats: &mut DmlOmmlAuditStats,
    rep: &mut ValidationReport,
) {
    if strict_schema_mode && !is_known_omml_local_name(local) {
        rep.push(
            "OMML_UNKNOWN_ELEMENT",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            format!("unrecognized Office Math element <{}>", el.qname),
        );
    }

    let required_children: &[&str] = match local {
        "f" => &["num", "den"],
        "rad" => &["e"],
        "nary" => &["e"],
        "sSup" => &["e", "sup"],
        "sSub" => &["e", "sub"],
        "sSubSup" => &["e", "sub", "sup"],
        "limLow" => &["e", "lim"],
        "limUpp" => &["e", "lim"],
        "func" => &["fName", "e"],
        "acc" | "bar" | "box" | "borderBox" | "groupChr" | "phant" => &["e"],
        _ => &[],
    };

    for &req_child in required_children {
        let present = el.child_elements().any(|c| c.local_name() == req_child);
        if !present {
            stats.malformed_math_constructs += 1;
            if strict_schema_mode {
                rep.push(
                    "OMML_MISSING_REQUIRED_ARG",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "<{}> is missing required argument <m:{}>",
                        el.qname, req_child
                    ),
                );
            }
        }
    }
}
