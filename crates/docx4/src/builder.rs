// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fluent `DocxBuilder` constructing valid multi-story `.docx` packages.

use crate::*;

/// Fluent DX-friendly builder constructing valid Phase 1 & Phase 2 multi-story `.docx` packages.
type SmartArtBuilderPart = (String, String, Vec<u8>, String, String, Vec<u8>);

pub struct DocxBuilder {
    header_text: Option<String>,
    footer_xml: Option<String>,
    body_xml_fragments: Vec<String>,
    footnotes: Vec<(i32, String)>,
    comments: Vec<(String, String, String)>,
    media_parts: Vec<(String, String, String, Vec<u8>)>,
    chart_parts: Vec<(String, String, Vec<u8>)>,
    smartart_parts: Vec<SmartArtBuilderPart>,
    has_dynamic_body_fields: bool,
    enable_korean_legal_numbering: bool,
    final_cols: Option<(usize, i32, bool)>,
    field_fonts: Option<TrueTypeFontRegistry>,
}

impl Default for DocxBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl DocxBuilder {
    pub fn new() -> Self {
        Self {
            header_text: None,
            footer_xml: None,
            body_xml_fragments: Vec::new(),
            footnotes: Vec::new(),
            comments: Vec::new(),
            media_parts: Vec::new(),
            chart_parts: Vec::new(),
            smartart_parts: Vec::new(),
            has_dynamic_body_fields: false,
            enable_korean_legal_numbering: false,
            final_cols: None,
            field_fonts: None,
        }
    }

    /// Uses `fonts` (for example [`TrueTypeFontRegistry::isolated`] filled from a
    /// host `SharedFontDb`) when `build` lays out the document to resolve
    /// `PAGE`/`NUMPAGES`/`TOC` fields, instead of probing system font folders.
    pub fn field_fonts(mut self, fonts: TrueTypeFontRegistry) -> Self {
        self.field_fonts = Some(fonts);
        self
    }

    /// Constructs a rich multi-element showcase sample builder containing a header,
    /// `Page X of Y` footer, headings, bilingual prose, a styled table, a DrawingML
    /// architecture diagram, a clustered column chart, and an Office Math equation.
    pub fn sample() -> Self {
        let quadratic_omml = concat!(
            "<m:r><m:t>x=</m:t></m:r>",
            "<m:f>",
            "<m:num><m:r><m:t>-b±</m:t></m:r><m:rad><m:radPr><m:degHide m:val=\"1\"/></m:radPr><m:deg><m:r><m:t>2</m:t></m:r></m:deg><m:e>",
            "<m:sSup><m:e><m:r><m:t>b</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup>",
            "<m:r><m:t>-4ac</m:t></m:r></m:e></m:rad></m:num>",
            "<m:den><m:r><m:t>2a</m:t></m:r></m:den>",
            "</m:f>"
        );
        Self::new()
            .header("docx4 Sample Document — Specification-Compliant Engine")
            .page_x_of_y_footer("docx4 Sample")
            .heading1("docx4 Engineering Showcase Report")
            .paragraph(
                "Deterministic pure-Rust ECMA-376 WordprocessingML (.docx) layout, rendering, and PDF 1.7 export with zero external Cargo dependencies.",
            )
            .paragraph(
                "한글 및 영문 다국어 조판, 표 분할, DrawingML 벡터 도형, ChartML 차트, Office Math 수식 및 0-LSB 결정적 렌더링 검증 샘플 문서입니다.",
            )
            .table(
                &[2400, 4400, 2226],
                &["Subsystem", "Capability", "Status"],
                &[
                    vec!["OPC / XML", "Fail-closed ZIP64 & SWAR XML 1.0", "Verified"],
                    vec!["Layout / Shaping", "UAX #9/#14/#50 + OpenType GSUB/GPOS", "Verified"],
                    vec!["Render / PDF", "4x AA PNG, SVG 1.1, PDF 1.7 subsetting", "Verified"],
                ],
            )
            .heading2_with_bookmark("Architecture, Charts & Math", "SecVisual", 10)
            .drawingml_group_architecture_diagram(
                "OPC & XML",
                "Zero-3P Parser",
                "Layout Engine",
                "Incremental COW",
                "Render & PDF",
                "0-LSB Parity",
            )
            .chart_column_clustered(
                "Quarterly Throughput (MB/s)",
                &["Q1", "Q2", "Q3", "Q4"],
                &[
                    ("docx4 Native", &[385.0, 412.0, 448.0, 490.0]),
                    ("docx4 WASM", &[240.0, 265.0, 290.0, 318.0]),
                ],
                7600,
                3400,
            )
            .paragraph_with_inline_omml("Quadratic formula: ", quadratic_omml, " (ECMA-376 Office Math)")
    }

    pub fn header(mut self, text: impl Into<String>) -> Self {
        self.header_text = Some(text.into());
        self
    }

    pub fn footer(mut self, text: impl Into<String>) -> Self {
        let escaped = escape_xml(&text.into());
        self.footer_xml = Some(format!(
            "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:color w:val=\"666666\"/><w:sz w:val=\"18\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
            escaped
        ));
        self
    }

    /// Dynamic 2-pass `Page X of Y` (`PAGE` / `NUMPAGES`) footer in standard OOXML `w:fldSimple`.
    pub fn page_x_of_y_footer(mut self, prefix_label: &str) -> Self {
        self.footer_xml = Some(format!(
            "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:color w:val=\"555555\"/><w:sz w:val=\"18\"/></w:rPr><w:t xml:space=\"preserve\">{} | Page </w:t></w:r><w:fldSimple w:instr=\"PAGE \\* Arabic\"><w:r><w:rPr><w:color w:val=\"555555\"/><w:sz w:val=\"18\"/></w:rPr><w:t>1</w:t></w:r></w:fldSimple><w:r><w:rPr><w:color w:val=\"555555\"/><w:sz w:val=\"18\"/></w:rPr><w:t xml:space=\"preserve\"> of </w:t></w:r><w:fldSimple w:instr=\"NUMPAGES \\* Arabic\"><w:r><w:rPr><w:color w:val=\"555555\"/><w:sz w:val=\"18\"/></w:rPr><w:t>1</w:t></w:r></w:fldSimple></w:p>",
            escape_xml(prefix_label)
        ));
        self
    }

    pub fn heading1(mut self, text: &str) -> Self {
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/><w:keepNext/><w:spacing w:before=\"220\" w:after=\"100\"/><w:outlineLvl w:val=\"0\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"1F4E79\"/><w:sz w:val=\"32\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
            escape_xml(text)
        ));
        self
    }

    pub fn heading2_with_bookmark(mut self, text: &str, bookmark_name: &str, bm_id: u32) -> Self {
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:pStyle w:val=\"Heading2\"/><w:keepNext/><w:spacing w:before=\"180\" w:after=\"80\"/><w:outlineLvl w:val=\"1\"/></w:pPr><w:bookmarkStart w:id=\"{}\" w:name=\"{}\"/><w:r><w:rPr><w:b/><w:color w:val=\"2F5597\"/><w:sz w:val=\"26\"/></w:rPr><w:t>{}</w:t></w:r><w:bookmarkEnd w:id=\"{}\"/></w:p>",
            bm_id,
            escape_xml(bookmark_name),
            escape_xml(text),
            bm_id
        ));
        self
    }

    pub fn toc_field(mut self, title: &str) -> Self {
        self.has_dynamic_body_fields = true;
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:before=\"120\" w:after=\"60\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"1F4E79\"/><w:sz w:val=\"24\"/></w:rPr><w:t>{}</w:t></w:r></w:p><w:p><w:pPr><w:spacing w:after=\"160\" w:line=\"260\" w:lineRule=\"auto\"/></w:pPr><w:fldSimple w:instr=\"TOC \\o &quot;1-2&quot; \\h\"><w:r><w:rPr><w:sz w:val=\"20\"/></w:rPr><w:t>목차 자동 생성 영역</w:t></w:r></w:fldSimple></w:p>",
            escape_xml(title)
        ));
        self
    }

    pub fn enable_korean_legal_list(mut self) -> Self {
        self.enable_korean_legal_numbering = true;
        self
    }

    /// Adds a numbered list item (`numId = 1` = Korean legal `제1조` / `가.` / `1)` hierarchy, `numId = 2` = bullets).
    pub fn numbered_item(mut self, num_id: i32, ilvl: u8, text: &str) -> Self {
        self.enable_korean_legal_numbering = true;
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{}\"/></w:numPr><w:spacing w:after=\"100\" w:line=\"264\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
            ilvl,
            num_id,
            escape_xml(text)
        ));
        self
    }

    /// Ends the current single-column band with a continuous section break so subsequent content flows in N columns,
    /// or configures the document's final section column layout (`num_cols`, `space_twip`, `draw_sep`).
    pub fn end_single_column_band_before_columns(
        mut self,
        num_cols: usize,
        space_twip: i32,
        draw_sep: bool,
    ) -> Self {
        self.body_xml_fragments
            .push("__SECT1_BREAK_PLACEHOLDER__".to_string());
        self.final_cols = Some((num_cols, space_twip, draw_sep));
        self
    }

    pub fn column_break(mut self) -> Self {
        self.body_xml_fragments
            .push(r#"<w:p><w:r><w:br w:type="column"/></w:r></w:p>"#.to_string());
        self
    }

    pub fn set_columns(mut self, num_cols: usize, space_twip: i32, draw_sep: bool) -> Self {
        self.final_cols = Some((num_cols, space_twip, draw_sep));
        self
    }

    /// Embeds a PNG image inline (`wp:inline`) inside a centered or left-aligned paragraph.
    pub fn inline_image_png(
        mut self,
        png_bytes: Vec<u8>,
        width_twip: i32,
        height_twip: i32,
        caption: Option<&str>,
    ) -> Self {
        let idx = self.media_parts.len() + 1;
        let rid = format!("rIdImg{}", idx);
        let target = format!("media/image{}.png", idx);
        self.media_parts
            .push((rid.clone(), target, "image/png".to_string(), png_bytes));
        let cx_emu = (width_twip as i64) * 635;
        let cy_emu = (height_twip as i64) * 635;
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:before=\"80\" w:after=\"60\"/></w:pPr><w:r><w:drawing><wp:inline xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{}\" cy=\"{}\"/><wp:docPr id=\"{}\" name=\"Picture {}\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:blipFill><a:blip r:embed=\"{}\"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
            cx_emu, cy_emu, 100 + idx, idx, rid
        ));
        if let Some(cap) = caption {
            self.body_xml_fragments.push(format!(
                "<w:p><w:pPr><w:spacing w:after=\"140\"/></w:pPr><w:r><w:rPr><w:i/><w:color w:val=\"555555\"/><w:sz w:val=\"18\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                escape_xml(cap)
            ));
        }
        self
    }

    /// Embeds a floating right-aligned `wp:anchor` (`wrapSquare`) image so surrounding paragraph lines wrap alongside it!
    pub fn floating_right_image_png(
        mut self,
        png_bytes: Vec<u8>,
        width_twip: i32,
        height_twip: i32,
        accompanied_paragraph: &str,
    ) -> Self {
        let idx = self.media_parts.len() + 1;
        let rid = format!("rIdImg{}", idx);
        let target = format!("media/image{}.png", idx);
        self.media_parts
            .push((rid.clone(), target, "image/png".to_string(), png_bytes));
        let cx_emu = (width_twip as i64) * 635;
        let cy_emu = (height_twip as i64) * 635;
        let dist_lr = 180i64 * 635;
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:after=\"160\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:drawing><wp:anchor xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" distT=\"0\" distB=\"76200\" distL=\"{}\" distR=\"0\" simplePos=\"0\" relativeHeight=\"251658240\" behindDoc=\"0\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\"><wp:positionH relativeFrom=\"column\"><wp:align>right</wp:align></wp:positionH><wp:positionV relativeFrom=\"paragraph\"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx=\"{}\" cy=\"{}\"/><wp:wrapSquare wrapText=\"bothSides\"/><wp:docPr id=\"{}\" name=\"FloatingPic {}\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:blipFill><a:blip r:embed=\"{}\"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:anchor></w:drawing><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
            dist_lr,
            cx_emu,
            cy_emu,
            200 + idx,
            idx,
            rid,
            escape_xml(accompanied_paragraph)
        ));
        self
    }

    pub fn paragraph(mut self, text: &str) -> Self {
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:after=\"150\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
            escape_xml(text)
        ));
        self
    }

    /// Appends a centered ECMA-376 display math paragraph (`<w:p><m:oMathPara><m:oMath>...</m:oMath></m:oMathPara></w:p>`).
    pub fn omml_display_equation(mut self, omath_inner_xml: &str) -> Self {
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:before=\"120\" w:after=\"140\"/></w:pPr><m:oMathPara><m:oMathParaPr><m:jc m:val=\"center\"/></m:oMathParaPr><m:oMath>{}</m:oMath></m:oMathPara></w:p>",
            omath_inner_xml
        ));
        self
    }

    /// Appends a body paragraph containing mixed Korean/English prose and an inline `<m:oMath>` expression.
    pub fn paragraph_with_inline_omml(
        mut self,
        prefix: &str,
        omath_inner_xml: &str,
        suffix: &str,
    ) -> Self {
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:after=\"140\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r><m:oMath>{}</m:oMath><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            escape_xml(prefix),
            omath_inner_xml,
            escape_xml(suffix)
        ));
        self
    }

    /// Appends raw `<w:p>` or `<w:drawing>` XML fragment directly into `<w:body>`.
    pub fn raw_body_xml(mut self, xml_fragment: &str) -> Self {
        self.body_xml_fragments.push(xml_fragment.to_string());
        self
    }

    /// Appends a multi-shape DrawingML `wpg:wgp` group architecture diagram with nested 2D affine transforms,
    /// rich multi-paragraph `wps:txbx` textboxes, block arrows (`rightArrow`, `chevron`), and dashed/solid
    /// vector connectors (`a:headEnd` / `a:tailEnd` rotated arrowheads).
    pub fn drawingml_group_architecture_diagram(
        mut self,
        box1_title: &str,
        box1_detail: &str,
        box2_title: &str,
        box2_detail: &str,
        box3_title: &str,
        box3_detail: &str,
    ) -> Self {
        let frag = format!(
            concat!(
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:before=\"100\" w:after=\"140\"/></w:pPr>",
                "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">",
                "<wp:extent cx=\"5715000\" cy=\"1587500\"/>",
                "<wp:docPr id=\"400\" name=\"Phase4VectorPipeline\"/>",
                "<a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/word/2010/wordprocessingGroup\">",
                "<wpg:wgp>",
                "<wpg:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"5715000\" cy=\"1587500\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"9000000\" cy=\"2500000\"/></a:xfrm></wpg:grpSpPr>",
                "<wps:wsp><wps:cNvPr id=\"401\" name=\"Stage1Textbox\"/>",
                "<wps:spPr><a:xfrm><a:off x=\"80000\" y=\"180000\"/><a:ext cx=\"2350000\" cy=\"1450000\"/></a:xfrm>",
                "<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val 14000\"/></a:avLst></a:prstGeom>",
                "<a:solidFill><a:srgbClr val=\"EFF6FF\"/></a:solidFill>",
                "<a:ln w=\"22225\"><a:solidFill><a:srgbClr val=\"1D4ED8\"/></a:solidFill></a:ln></wps:spPr>",
                "<wps:txbx><w:txbxContent>",
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"30\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"1E3A8A\"/><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"0\"/></w:pPr><w:r><w:rPr><w:color w:val=\"334155\"/><w:sz w:val=\"16\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                "</w:txbxContent></wps:txbx>",
                "<wps:bodyPr anchor=\"ctr\" lIns=\"57150\" tIns=\"38100\" rIns=\"57150\" bIns=\"38100\"/></wps:wsp>",
                "<wps:wsp><wps:cNvPr id=\"402\" name=\"ArrowStage1To2\"/>",
                "<wps:spPr><a:xfrm><a:off x=\"2510000\" y=\"640000\"/><a:ext cx=\"720000\" cy=\"520000\"/></a:xfrm>",
                "<a:prstGeom prst=\"rightArrow\"><a:avLst/></a:prstGeom>",
                "<a:solidFill><a:srgbClr val=\"2563EB\"/></a:solidFill>",
                "<a:ln w=\"12700\"><a:solidFill><a:srgbClr val=\"1E40AF\"/></a:solidFill></a:ln></wps:spPr></wps:wsp>",
                "<wpg:grpSp>",
                "<wpg:grpSpPr><a:xfrm><a:off x=\"3310000\" y=\"180000\"/><a:ext cx=\"5610000\" cy=\"1450000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"5610000\" cy=\"1450000\"/></a:xfrm></wpg:grpSpPr>",
                "<wps:wsp><wps:cNvPr id=\"403\" name=\"Stage2Textbox\"/>",
                "<wps:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"2420000\" cy=\"1450000\"/></a:xfrm>",
                "<a:prstGeom prst=\"flowChartProcess\"><a:avLst/></a:prstGeom>",
                "<a:solidFill><a:srgbClr val=\"ECFDF5\"/></a:solidFill>",
                "<a:ln w=\"22225\"><a:solidFill><a:srgbClr val=\"047857\"/></a:solidFill></a:ln></wps:spPr>",
                "<wps:txbx><w:txbxContent>",
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"30\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"065F46\"/><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"0\"/></w:pPr><w:r><w:rPr><w:color w:val=\"334155\"/><w:sz w:val=\"16\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                "</w:txbxContent></wps:txbx>",
                "<wps:bodyPr anchor=\"ctr\" lIns=\"57150\" tIns=\"38100\" rIns=\"57150\" bIns=\"38100\"/></wps:wsp>",
                "<wps:wsp><wps:cNvPr id=\"404\" name=\"ArrowStage2To3\"/>",
                "<wps:spPr><a:xfrm><a:off x=\"2510000\" y=\"460000\"/><a:ext cx=\"620000\" cy=\"520000\"/></a:xfrm>",
                "<a:prstGeom prst=\"chevron\"><a:avLst/></a:prstGeom>",
                "<a:solidFill><a:srgbClr val=\"059669\"/></a:solidFill></wps:spPr></wps:wsp>",
                "<wps:wsp><wps:cNvPr id=\"405\" name=\"Stage3Textbox\"/>",
                "<wps:spPr><a:xfrm><a:off x=\"3210000\" y=\"0\"/><a:ext cx=\"2400000\" cy=\"1450000\"/></a:xfrm>",
                "<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val 14000\"/></a:avLst></a:prstGeom>",
                "<a:solidFill><a:srgbClr val=\"FEF3C7\"/></a:solidFill>",
                "<a:ln w=\"22225\"><a:solidFill><a:srgbClr val=\"B45309\"/></a:solidFill></a:ln></wps:spPr>",
                "<wps:txbx><w:txbxContent>",
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"30\"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val=\"92400E\"/><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"0\"/></w:pPr><w:r><w:rPr><w:color w:val=\"334155\"/><w:sz w:val=\"16\"/></w:rPr><w:t>{}</w:t></w:r></w:p>",
                "</w:txbxContent></wps:txbx>",
                "<wps:bodyPr anchor=\"ctr\" lIns=\"57150\" tIns=\"38100\" rIns=\"57150\" bIns=\"38100\"/></wps:wsp>",
                "</wpg:grpSp>",
                "<wps:wsp><wps:cNvPr id=\"406\" name=\"FeedbackDashedConnector\"/>",
                "<wps:spPr><a:xfrm flipV=\"1\"><a:off x=\"1250000\" y=\"1780000\"/><a:ext cx=\"6450000\" cy=\"420000\"/></a:xfrm>",
                "<a:prstGeom prst=\"bentConnector3\"><a:avLst><a:gd name=\"adj1\" fmla=\"val 50000\"/></a:avLst></a:prstGeom>",
                "<a:ln w=\"22225\"><a:solidFill><a:srgbClr val=\"DC2626\"/></a:solidFill><a:prstDash val=\"dash\"/><a:headEnd type=\"stealth\" w=\"med\" len=\"med\"/><a:tailEnd type=\"oval\" w=\"sm\" len=\"sm\"/></a:ln></wps:spPr></wps:wsp>",
                "</wpg:wgp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
            ),
            escape_xml(box1_title),
            escape_xml(box1_detail),
            escape_xml(box2_title),
            escape_xml(box2_detail),
            escape_xml(box3_title),
            escape_xml(box3_detail),
        );
        self.body_xml_fragments.push(frag);
        self
    }

    pub fn chart_xml(
        mut self,
        chart_space_xml: impl Into<String>,
        width_twip: i32,
        height_twip: i32,
    ) -> Self {
        let idx = self.chart_parts.len() + 1;
        let rid = format!("rIdChart{}", idx);
        let rel_target = format!("charts/chart{}.xml", idx);
        self.chart_parts
            .push((rid.clone(), rel_target, chart_space_xml.into().into_bytes()));
        let cx_emu = (width_twip as i64) * 635;
        let cy_emu = (height_twip as i64) * 635;
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:before=\"100\" w:after=\"140\"/></w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{}\" cy=\"{}\"/><wp:docPr id=\"{}\" name=\"Chart {}\"/><wp:cNvGraphicFramePr/><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"{}\"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
            cx_emu,
            cy_emu,
            500 + idx,
            idx,
            rid
        ));
        self
    }

    pub fn chart_column_clustered(
        self,
        title: &str,
        categories: &[&str],
        series: &[(&str, &[f64])],
        width_twip: i32,
        height_twip: i32,
    ) -> Self {
        let mut ser_xml = String::new();
        for (si, (sname, vals)) in series.iter().enumerate() {
            let col = OFFICE_ACCENT_HEX[si % OFFICE_ACCENT_HEX.len()];
            let mut cat_pts = String::new();
            for (ci, c) in categories.iter().enumerate() {
                cat_pts.push_str(&format!(
                    "<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>",
                    ci,
                    escape_xml(c)
                ));
            }
            let mut val_pts = String::new();
            for (vi, v) in vals.iter().enumerate() {
                val_pts.push_str(&format!("<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>", vi, v));
            }
            ser_xml.push_str(&format!(
                "<c:ser><c:idx val=\"{}\"/><c:order val=\"{}\"/><c:tx><c:v>{}</c:v></c:tx><c:spPr><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill></c:spPr><c:cat><c:strRef><c:strCache><c:ptCount val=\"{}\" />{}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val=\"{}\" />{}</c:numCache></c:numRef></c:val></c:ser>",
                si,
                si,
                escape_xml(sname),
                col,
                categories.len(),
                cat_pts,
                vals.len(),
                val_pts
            ));
        }
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/><c:plotArea><c:barChart><c:barDir val=\"col\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/>{}<c:gapWidth val=\"150\"/><c:axId val=\"101\"/><c:axId val=\"102\"/></c:barChart><c:catAx><c:axId val=\"101\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:crossAx val=\"102\"/></c:catAx><c:valAx><c:axId val=\"102\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/><c:majorGridlines/><c:crossAx val=\"101\"/></c:valAx></c:plotArea><c:legend><c:legendPos val=\"b\"/><c:overlay val=\"0\"/></c:legend></c:chart></c:chartSpace>",
            escape_xml(title),
            ser_xml
        );
        self.chart_xml(xml, width_twip, height_twip)
    }

    pub fn chart_line_smooth(
        self,
        title: &str,
        categories: &[&str],
        series: &[(&str, &[f64])],
        width_twip: i32,
        height_twip: i32,
    ) -> Self {
        let mut ser_xml = String::new();
        for (si, (sname, vals)) in series.iter().enumerate() {
            let col = OFFICE_ACCENT_HEX[si % OFFICE_ACCENT_HEX.len()];
            let mut cat_pts = String::new();
            for (ci, c) in categories.iter().enumerate() {
                cat_pts.push_str(&format!(
                    "<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>",
                    ci,
                    escape_xml(c)
                ));
            }
            let mut val_pts = String::new();
            for (vi, v) in vals.iter().enumerate() {
                val_pts.push_str(&format!("<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>", vi, v));
            }
            ser_xml.push_str(&format!(
                "<c:ser><c:idx val=\"{}\"/><c:order val=\"{}\"/><c:tx><c:v>{}</c:v></c:tx><c:spPr><a:ln w=\"28575\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill></a:ln></c:spPr><c:marker><c:symbol val=\"circle\"/></c:marker><c:cat><c:strRef><c:strCache><c:ptCount val=\"{}\" />{}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val=\"{}\" />{}</c:numCache></c:numRef></c:val><c:smooth val=\"1\"/></c:ser>",
                si,
                si,
                escape_xml(sname),
                col,
                categories.len(),
                cat_pts,
                vals.len(),
                val_pts
            ));
        }
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/><c:plotArea><c:lineChart><c:grouping val=\"standard\"/>{}<c:axId val=\"201\"/><c:axId val=\"202\"/></c:lineChart><c:catAx><c:axId val=\"201\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:crossAx val=\"202\"/></c:catAx><c:valAx><c:axId val=\"202\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/><c:majorGridlines/><c:crossAx val=\"201\"/></c:valAx></c:plotArea><c:legend><c:legendPos val=\"b\"/><c:overlay val=\"0\"/></c:legend></c:chart></c:chartSpace>",
            escape_xml(title),
            ser_xml
        );
        self.chart_xml(xml, width_twip, height_twip)
    }

    pub fn chart_pie(
        self,
        title: &str,
        slices: &[(&str, f64)],
        doughnut_hole_pct: Option<u8>,
        width_twip: i32,
        height_twip: i32,
    ) -> Self {
        let mut cat_pts = String::new();
        let mut val_pts = String::new();
        for (i, &(lbl, v)) in slices.iter().enumerate() {
            cat_pts.push_str(&format!(
                "<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>",
                i,
                escape_xml(lbl)
            ));
            val_pts.push_str(&format!("<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>", i, v));
        }
        let ser_body = format!(
            "<c:varyColors val=\"1\"/><c:ser><c:idx val=\"0\"/><c:order val=\"0\"/><c:tx><c:v>{}</c:v></c:tx><c:dLbls><c:showVal val=\"0\"/><c:showPercent val=\"1\"/></c:dLbls><c:cat><c:strRef><c:strCache><c:ptCount val=\"{}\"/>{}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val=\"{}\"/>{}</c:numCache></c:numRef></c:val></c:ser>",
            escape_xml(title),
            slices.len(),
            cat_pts,
            slices.len(),
            val_pts
        );
        let plot_tag = match doughnut_hole_pct {
            Some(hole) => format!(
                "<c:doughnutChart>{}<c:firstSliceAng val=\"0\"/><c:holeSize val=\"{}\"/></c:doughnutChart>",
                ser_body,
                hole.clamp(15, 85)
            ),
            None => format!(
                "<c:pieChart>{}<c:firstSliceAng val=\"0\"/></c:pieChart>",
                ser_body
            ),
        };
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/><c:plotArea>{}</c:plotArea><c:legend><c:legendPos val=\"r\"/><c:overlay val=\"0\"/></c:legend></c:chart></c:chartSpace>",
            escape_xml(title),
            plot_tag
        );
        self.chart_xml(xml, width_twip, height_twip)
    }

    pub fn chart_scatter_with_linear_trendline(
        self,
        title: &str,
        series_name: &str,
        points: &[(f64, f64)],
        width_twip: i32,
        height_twip: i32,
    ) -> Self {
        let mut x_pts = String::new();
        let mut y_pts = String::new();
        for (i, &(xv, yv)) in points.iter().enumerate() {
            x_pts.push_str(&format!("<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>", i, xv));
            y_pts.push_str(&format!("<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>", i, yv));
        }
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/><c:plotArea><c:scatterChart><c:scatterStyle val=\"lineMarker\"/><c:varyColors val=\"0\"/><c:ser><c:idx val=\"0\"/><c:order val=\"0\"/><c:tx><c:v>{}</c:v></c:tx><c:spPr><a:ln><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val=\"circle\"/></c:marker><c:trendline><c:trendlineType val=\"linear\"/></c:trendline><c:xVal><c:numRef><c:numCache><c:ptCount val=\"{}\"/>{}</c:numCache></c:numRef></c:xVal><c:yVal><c:numRef><c:numCache><c:ptCount val=\"{}\"/>{}</c:numCache></c:numRef></c:yVal></c:ser><c:axId val=\"301\"/><c:axId val=\"302\"/></c:scatterChart><c:valAx><c:axId val=\"301\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:majorGridlines/><c:crossAx val=\"302\"/></c:valAx><c:valAx><c:axId val=\"302\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/><c:majorGridlines/><c:crossAx val=\"301\"/></c:valAx></c:plotArea><c:legend><c:legendPos val=\"b\"/><c:overlay val=\"0\"/></c:legend></c:chart></c:chartSpace>",
            escape_xml(title),
            escape_xml(series_name),
            points.len(),
            x_pts,
            points.len(),
            y_pts
        );
        self.chart_xml(xml, width_twip, height_twip)
    }

    pub fn smartart_process(
        mut self,
        step_labels: &[&str],
        width_twip: i32,
        height_twip: i32,
    ) -> Self {
        let idx = self.smartart_parts.len() + 1;
        let dm_rid = format!("rIdDiagData{}", idx);
        let drw_rid = format!("rIdDiagDraw{}", idx);
        let dm_target = format!("diagrams/data{}.xml", idx);
        let drw_target = format!("diagrams/drawing{}.xml", idx);

        let n = step_labels.len().max(1);
        let cx_emu = (width_twip.max(1800) as i64) * 635;
        let cy_emu = (height_twip.max(720) as i64) * 635;

        let mut pt_xml = String::from(
            "<dgm:pt modelId=\"{00000000-0000-0000-0000-000000000000}\" type=\"doc\"/>",
        );
        for (i, &lbl) in step_labels.iter().enumerate() {
            pt_xml.push_str(&format!(
                "<dgm:pt modelId=\"{{00000000-0000-0000-0000-{:012}}}\" type=\"node\"><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></dgm:t></dgm:pt>",
                i + 1,
                escape_xml(lbl)
            ));
        }
        let data_xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<dgm:dataModel xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:dsp=\"http://schemas.microsoft.com/office/drawing/2008/diagram\"><dgm:ptLst>{}</dgm:ptLst><dgm:cxnLst/><dgm:bg/><dgm:whole/><dgm:extLst><a:ext uri=\"http://schemas.microsoft.com/office/drawing/2008/diagram\"><dsp:dataModelExt relId=\"{}\" minVer=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\"/></a:ext></dgm:extLst></dgm:dataModel>",
            pt_xml, drw_rid
        );

        let arrow_slots = n.saturating_sub(1) as i64;
        let arrow_w_emu = if arrow_slots > 0 {
            (cx_emu / ((n as i64) * 5)).clamp(90_000, 260_000)
        } else {
            0
        };
        let gap_emu = if arrow_slots > 0 { 45_000i64 } else { 0 };
        let box_w_emu = ((cx_emu - arrow_slots * (arrow_w_emu + gap_emu * 2) - 50_000)
            / (n as i64))
            .max(240_000);
        let box_h_emu = ((cy_emu * 72) / 100).max(240_000);
        let box_y_emu = (cy_emu - box_h_emu) / 2;
        let palette = ["2F5597", "2E75B6", "548235", "C55A11", "BF9000", "70AD47"];

        let mut sp_xml = String::new();
        let mut cur_x_emu = 25_000i64;
        for (i, &lbl) in step_labels.iter().enumerate() {
            let col = palette[i % palette.len()];
            let sid = 700 + i * 2 + 1;
            sp_xml.push_str(&format!(
                "<dsp:sp modelId=\"{{00000000-0000-0000-0000-{:012}}}\"><dsp:nvSpPr><dsp:cNvPr id=\"{}\" name=\"SmartArtNode{}\"/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val 14000\"/></a:avLst></a:prstGeom><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill><a:ln><a:noFill/></a:ln></dsp:spPr><dsp:txBody><a:bodyPr lIns=\"45720\" tIns=\"38100\" rIns=\"45720\" bIns=\"38100\" anchor=\"ctr\"/><a:lstStyle/><a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr sz=\"1050\" b=\"1\"><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></dsp:txXfrm></dsp:sp>",
                i + 1,
                sid,
                i + 1,
                cur_x_emu,
                box_y_emu,
                box_w_emu,
                box_h_emu,
                col,
                escape_xml(lbl),
                cur_x_emu,
                box_y_emu,
                box_w_emu,
                box_h_emu
            ));
            cur_x_emu += box_w_emu;
            if i + 1 < n {
                cur_x_emu += gap_emu;
                let ah = (box_h_emu * 38) / 100;
                let ay = box_y_emu + (box_h_emu - ah) / 2;
                sp_xml.push_str(&format!(
                    "<dsp:sp modelId=\"{{00000000-0000-0000-0001-{:012}}}\"><dsp:nvSpPr><dsp:cNvPr id=\"{}\" name=\"SmartArtArrow{}\"/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rightArrow\"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val=\"9DC3E6\"/></a:solidFill><a:ln><a:noFill/></a:ln></dsp:spPr></dsp:sp>",
                    i + 1,
                    sid + 1,
                    i + 1,
                    cur_x_emu,
                    ay,
                    arrow_w_emu,
                    ah
                ));
                cur_x_emu += arrow_w_emu + gap_emu;
            }
        }
        let drawing_xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<dsp:drawing xmlns:dsp=\"http://schemas.microsoft.com/office/drawing/2008/diagram\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>{}</dsp:spTree></dsp:drawing>",
            sp_xml
        );

        self.smartart_parts.push((
            dm_rid.clone(),
            dm_target,
            data_xml.into_bytes(),
            drw_rid,
            drw_target,
            drawing_xml.into_bytes(),
        ));

        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:before=\"100\" w:after=\"140\"/></w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{}\" cy=\"{}\"/><wp:docPr id=\"{}\" name=\"SmartArt {}\"/><wp:cNvGraphicFramePr/><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\"><dgm:relIds xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" r:dm=\"{}\" r:lo=\"rIdDiagLayout{}\" r:qs=\"rIdDiagStyle{}\" r:cs=\"rIdDiagColor{}\"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
            cx_emu,
            cy_emu,
            600 + idx,
            idx,
            dm_rid,
            idx,
            idx,
            idx
        ));
        self
    }

    pub fn paragraph_with_pageref(
        mut self,
        prefix: &str,
        bookmark_target: &str,
        suffix: &str,
    ) -> Self {
        self.has_dynamic_body_fields = true;
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:after=\"150\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r><w:fldSimple w:instr=\"PAGEREF {}\"><w:r><w:rPr><w:b/><w:color w:val=\"0563C1\"/><w:sz w:val=\"21\"/></w:rPr><w:t>1</w:t></w:r></w:fldSimple><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            escape_xml(prefix),
            escape_xml(bookmark_target),
            escape_xml(suffix)
        ));
        self
    }

    pub fn paragraph_with_redline(
        mut self,
        prefix: &str,
        deleted: &str,
        inserted: &str,
        suffix: &str,
        author: &str,
    ) -> Self {
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:after=\"150\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r><w:del w:id=\"10\" w:author=\"{}\" w:date=\"2026-12-22T13:00:00Z\"><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:delText>{}</w:delText></w:r></w:del><w:ins w:id=\"11\" w:author=\"{}\" w:date=\"2026-12-22T13:00:00Z\"><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:ins><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            escape_xml(prefix),
            escape_xml(author),
            escape_xml(deleted),
            escape_xml(author),
            escape_xml(inserted),
            escape_xml(suffix)
        ));
        self
    }

    pub fn paragraph_with_footnote(
        mut self,
        body_text: &str,
        footnote_id: i32,
        footnote_text: &str,
    ) -> Self {
        self.footnotes
            .push((footnote_id, footnote_text.to_string()));
        self.body_xml_fragments.push(format!(
            "<w:p><w:pPr><w:spacing w:after=\"150\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"21\"/></w:rPr><w:t>{}</w:t></w:r><w:r><w:rPr><w:vertAlign w:val=\"superscript\"/><w:sz w:val=\"21\"/></w:rPr><w:footnoteReference w:id=\"{}\"/></w:r></w:p>",
            escape_xml(body_text),
            footnote_id
        ));
        self
    }

    pub fn add_comment(mut self, id: &str, author: &str, text: &str) -> Self {
        self.comments
            .push((id.to_string(), author.to_string(), text.to_string()));
        self
    }

    pub fn table(mut self, col_widths_twip: &[i32], headers: &[&str], rows: &[Vec<&str>]) -> Self {
        let mut s = String::from(
            "<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblBorders><w:top w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:left w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:right w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:insideH w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:insideV w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/></w:tblBorders><w:tblCellMar><w:top w:w=\"72\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/><w:bottom w:w=\"72\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>",
        );
        for &w in col_widths_twip {
            s.push_str(&format!("<w:gridCol w:w=\"{}\"/>", w));
        }
        s.push_str("</w:tblGrid>");

        if !headers.is_empty() {
            s.push_str("<w:tr><w:trPr><w:tblHeader/><w:cantSplit/></w:trPr>");
            for (i, h) in headers.iter().enumerate() {
                let cw = col_widths_twip.get(i).copied().unwrap_or(2400);
                s.push_str(&format!(
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"D9E2F3\"/></w:tcPr><w:p><w:r><w:rPr><w:b/><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p></w:tc>",
                    cw,
                    escape_xml(h)
                ));
            }
            s.push_str("</w:tr>");
        }

        for row in rows {
            s.push_str("<w:tr><w:trPr><w:cantSplit/></w:trPr>");
            for (i, cell_txt) in row.iter().enumerate() {
                let cw = col_widths_twip.get(i).copied().unwrap_or(2400);
                s.push_str(&format!(
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/></w:tcPr><w:p><w:r><w:rPr><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p></w:tc>",
                    cw,
                    escape_xml(cell_txt)
                ));
            }
            s.push_str("</w:tr>");
        }
        s.push_str("</w:tbl>");
        self.body_xml_fragments.push(s);
        self
    }

    /// Table supporting vertical cell merging (`vMerge`: `Some(true)` = `restart`, `Some(false)` = `continue`).
    pub fn table_with_vmerge(
        mut self,
        col_widths_twip: &[i32],
        headers: &[&str],
        rows: &[Vec<(&str, Option<bool>)>],
    ) -> Self {
        let mut s = String::from(
            "<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblBorders><w:top w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:left w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:right w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:insideH w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/><w:insideV w:val=\"single\" w:sz=\"6\" w:space=\"0\" w:color=\"333333\"/></w:tblBorders><w:tblCellMar><w:top w:w=\"72\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/><w:bottom w:w=\"72\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>",
        );
        for &w in col_widths_twip {
            s.push_str(&format!("<w:gridCol w:w=\"{}\"/>", w));
        }
        s.push_str("</w:tblGrid>");

        if !headers.is_empty() {
            s.push_str("<w:tr><w:trPr><w:tblHeader/><w:cantSplit/></w:trPr>");
            for (i, h) in headers.iter().enumerate() {
                let cw = col_widths_twip.get(i).copied().unwrap_or(2400);
                s.push_str(&format!(
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"D9E2F3\"/></w:tcPr><w:p><w:r><w:rPr><w:b/><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p></w:tc>",
                    cw,
                    escape_xml(h)
                ));
            }
            s.push_str("</w:tr>");
        }

        for row in rows {
            s.push_str("<w:tr><w:trPr><w:cantSplit/></w:trPr>");
            for (i, &(cell_txt, vm)) in row.iter().enumerate() {
                let cw = col_widths_twip.get(i).copied().unwrap_or(2400);
                let vm_xml = match vm {
                    Some(true) => "<w:vMerge w:val=\"restart\"/><w:vAlign w:val=\"center\"/><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F1F5F9\"/>",
                    Some(false) => "<w:vMerge/>",
                    None => "",
                };
                s.push_str(&format!(
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>{}</w:tcPr><w:p><w:r><w:rPr><w:sz w:val=\"19\"/></w:rPr><w:t>{}</w:t></w:r></w:p></w:tc>",
                    cw,
                    vm_xml,
                    escape_xml(cell_txt)
                ));
            }
            s.push_str("</w:tr>");
        }
        s.push_str("</w:tbl>");
        self.body_xml_fragments.push(s);
        self
    }

    pub fn build(self) -> Result<Docx, DocxDiagnostic> {
        let mut ct = ContentTypesManifest::default();
        ct.defaults.insert(
            "rels".to_string(),
            "application/vnd.openxmlformats-package.relationships+xml".to_string(),
        );
        ct.defaults
            .insert("xml".to_string(), "application/xml".to_string());
        ct.defaults
            .insert("png".to_string(), "image/png".to_string());
        ct.defaults
            .insert("jpeg".to_string(), "image/jpeg".to_string());
        ct.defaults
            .insert("jpg".to_string(), "image/jpeg".to_string());
        ct.register_override(
            "word/document.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
        );
        ct.register_override(
            "word/styles.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml",
        );
        ct.register_override(
            "word/settings.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml",
        );

        let mut pkg = OpcPackage {
            entries: BTreeMap::new(),
            rels: BTreeMap::new(),
            content_types: None,
        };

        let root_rels = b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>";
        pkg.update_part("_rels/.rels", root_rels.to_vec())?;

        let mut doc_rels_xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rIdStyles\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/><Relationship Id=\"rIdSettings\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings\" Target=\"settings.xml\"/>",
        );
        let mut sect_refs = String::new();

        if self.enable_korean_legal_numbering {
            doc_rels_xml.push_str("<Relationship Id=\"rIdNumbering\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>");
            ct.register_override(
                "word/numbering.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml",
            );
            let num_xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:abstractNum w:abstractNumId=\"1\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"decimal\"/><w:lvlText w:val=\"%1.\"/><w:pPr><w:ind w:left=\"480\" w:hanging=\"360\"/></w:pPr><w:rPr><w:color w:val=\"1F4E79\"/></w:rPr></w:lvl><w:lvl w:ilvl=\"1\"><w:start w:val=\"1\"/><w:numFmt w:val=\"ganada\"/><w:lvlText w:val=\"%2.\"/><w:pPr><w:ind w:left=\"840\" w:hanging=\"360\"/></w:pPr></w:lvl><w:lvl w:ilvl=\"2\"><w:start w:val=\"1\"/><w:numFmt w:val=\"decimal\"/><w:lvlText w:val=\"(%3)\"/><w:pPr><w:ind w:left=\"1200\" w:hanging=\"360\"/></w:pPr></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId=\"2\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"&#x2022;\"/><w:pPr><w:ind w:left=\"480\" w:hanging=\"280\"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"1\"/></w:num><w:num w:numId=\"2\"><w:abstractNumId w:val=\"2\"/></w:num></w:numbering>";
            pkg.update_part("word/numbering.xml", num_xml.to_vec())?;
        }

        for (rid, rel_target, _mime, img_bytes) in &self.media_parts {
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"{}\"/>",
                rid, rel_target
            ));
            pkg.update_part(&format!("word/{}", rel_target), img_bytes.clone())?;
        }

        for (rid, rel_target, chart_bytes) in &self.chart_parts {
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart\" Target=\"{}\"/>",
                rid, rel_target
            ));
            let part_path = format!("word/{}", rel_target);
            ct.register_override(
                &part_path,
                "application/vnd.openxmlformats-officedocument.drawingml.chart+xml",
            );
            pkg.update_part(&part_path, chart_bytes.clone())?;
        }

        for (sa_i, (dm_rid, dm_target, dm_bytes, drw_rid, drw_target, drw_bytes)) in
            self.smartart_parts.iter().enumerate()
        {
            let idx = sa_i + 1;
            let lo_target = format!("diagrams/layout{}.xml", idx);
            let qs_target = format!("diagrams/quickStyle{}.xml", idx);
            let cs_target = format!("diagrams/colors{}.xml", idx);
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramData\" Target=\"{}\"/>",
                dm_rid, dm_target
            ));
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"{}\" Type=\"http://schemas.microsoft.com/office/2007/relationships/diagramDrawing\" Target=\"{}\"/>",
                drw_rid, drw_target
            ));
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"rIdDiagLayout{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramLayout\" Target=\"{}\"/>",
                idx, lo_target
            ));
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"rIdDiagStyle{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramQuickStyle\" Target=\"{}\"/>",
                idx, qs_target
            ));
            doc_rels_xml.push_str(&format!(
                "<Relationship Id=\"rIdDiagColor{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramColors\" Target=\"{}\"/>",
                idx, cs_target
            ));
            let dm_path = format!("word/{}", dm_target);
            let drw_path = format!("word/{}", drw_target);
            let lo_path = format!("word/{}", lo_target);
            let qs_path = format!("word/{}", qs_target);
            let cs_path = format!("word/{}", cs_target);
            ct.register_override(
                &dm_path,
                "application/vnd.openxmlformats-officedocument.drawingml.diagramData+xml",
            );
            ct.register_override(
                &drw_path,
                "application/vnd.ms-office.drawingml.diagramDrawing+xml",
            );
            ct.register_override(
                &lo_path,
                "application/vnd.openxmlformats-officedocument.drawingml.diagramLayout+xml",
            );
            ct.register_override(
                &qs_path,
                "application/vnd.openxmlformats-officedocument.drawingml.diagramStyle+xml",
            );
            ct.register_override(
                &cs_path,
                "application/vnd.openxmlformats-officedocument.drawingml.diagramColors+xml",
            );
            pkg.update_part(&dm_path, dm_bytes.clone())?;
            pkg.update_part(&drw_path, drw_bytes.clone())?;
            pkg.update_part(
                &lo_path,
                b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><dgm:layoutDef xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" uniqueId=\"urn:microsoft.com/office/officeart/2005/8/layout/process1\"><dgm:layoutNode name=\"diagram\"/></dgm:layoutDef>".to_vec(),
            )?;
            pkg.update_part(
                &qs_path,
                b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><dgm:styleDef xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" uniqueId=\"urn:microsoft.com/office/officeart/2005/8/quickstyle/simple1\"><dgm:styleLbl name=\"node0\"/></dgm:styleDef>".to_vec(),
            )?;
            pkg.update_part(
                &cs_path,
                b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><dgm:colorsDef xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" uniqueId=\"urn:microsoft.com/office/officeart/2005/8/colors/accent1_2\"><dgm:styleClrLst name=\"node0\"/></dgm:colorsDef>".to_vec(),
            )?;
        }

        if let Some(ht) = &self.header_text {
            doc_rels_xml.push_str("<Relationship Id=\"rIdHeader1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/header\" Target=\"header1.xml\"/>");
            sect_refs.push_str("<w:headerReference w:type=\"default\" r:id=\"rIdHeader1\"/>");
            ct.register_override(
                "word/header1.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml",
            );
            let h_xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:hdr xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:p><w:pPr><w:jc w:val=\"right\"/></w:pPr><w:r><w:rPr><w:color w:val=\"666666\"/><w:sz w:val=\"18\"/></w:rPr><w:t>{}</w:t></w:r></w:p></w:hdr>",
                escape_xml(ht)
            );
            pkg.update_part("word/header1.xml", h_xml.into_bytes())?;
        }

        if let Some(f_body) = &self.footer_xml {
            doc_rels_xml.push_str("<Relationship Id=\"rIdFooter1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer\" Target=\"footer1.xml\"/>");
            sect_refs.push_str("<w:footerReference w:type=\"default\" r:id=\"rIdFooter1\"/>");
            ct.register_override(
                "word/footer1.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml",
            );
            let f_xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:ftr xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">{}</w:ftr>",
                f_body
            );
            pkg.update_part("word/footer1.xml", f_xml.into_bytes())?;
        }

        if !self.footnotes.is_empty() {
            doc_rels_xml.push_str("<Relationship Id=\"rIdFootnotes\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes\" Target=\"footnotes.xml\"/>");
            ct.register_override(
                "word/footnotes.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml",
            );
            let mut fn_xml = String::from(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:footnotes xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>",
            );
            for (fid, ftxt) in &self.footnotes {
                fn_xml.push_str(&format!(
                    "<w:footnote w:id=\"{}\"><w:p><w:r><w:rPr><w:color w:val=\"444444\"/><w:sz w:val=\"18\"/></w:rPr><w:t>[{}] {}</w:t></w:r></w:p></w:footnote>",
                    fid,
                    fid,
                    escape_xml(ftxt)
                ));
            }
            fn_xml.push_str("</w:footnotes>");
            pkg.update_part("word/footnotes.xml", fn_xml.into_bytes())?;
        }

        if !self.comments.is_empty() {
            doc_rels_xml.push_str("<Relationship Id=\"rIdComments\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments\" Target=\"comments.xml\"/>");
            ct.register_override(
                "word/comments.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml",
            );
            let mut cm_xml = String::from(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:comments xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">",
            );
            for (cid, cauthor, ctxt) in &self.comments {
                cm_xml.push_str(&format!(
                    "<w:comment w:id=\"{}\" w:author=\"{}\" w:date=\"2026-12-22T13:00:00Z\"><w:p><w:r><w:t>{}</w:t></w:r></w:p></w:comment>",
                    escape_xml(cid),
                    escape_xml(cauthor),
                    escape_xml(ctxt)
                ));
            }
            cm_xml.push_str("</w:comments>");
            pkg.update_part("word/comments.xml", cm_xml.into_bytes())?;
        }

        doc_rels_xml.push_str("</Relationships>");
        pkg.update_part("word/_rels/document.xml.rels", doc_rels_xml.into_bytes())?;

        let styles_xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Carlito\" w:hAnsi=\"Carlito\" w:eastAsia=\"Noto Sans CJK KR\" w:cs=\"Carlito\"/><w:sz w:val=\"21\"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style><w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:pPr><w:keepNext/><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:b/><w:color w:val=\"1F4E79\"/><w:sz w:val=\"32\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Heading2\"><w:name w:val=\"heading 2\"/><w:pPr><w:keepNext/><w:outlineLvl w:val=\"1\"/></w:pPr><w:rPr><w:b/><w:color w:val=\"2F5597\"/><w:sz w:val=\"26\"/></w:rPr></w:style></w:styles>";
        pkg.update_part("word/styles.xml", styles_xml.to_vec())?;

        let settings_xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:settings xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:defaultTabStop w:val=\"720\"/><w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>";
        pkg.update_part("word/settings.xml", settings_xml.to_vec())?;

        let cols_xml = match self.final_cols {
            Some((n, sp, sep)) => format!(
                "<w:cols w:num=\"{}\" w:space=\"{}\" w:sep=\"{}\"/>",
                n,
                sp,
                if sep { "1" } else { "0" }
            ),
            None => String::new(),
        };
        let cont_type = "";

        let mut doc_xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\" xmlns:wpg=\"http://schemas.microsoft.com/office/word/2010/wordprocessingGroup\" xmlns:wpc=\"http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas\"><w:body>",
        );
        let sect1_xml = format!(
            "<w:p><w:pPr><w:sectPr>{}<w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\"/><w:cols w:num=\"1\" w:space=\"720\"/></w:sectPr></w:pPr></w:p>",
            sect_refs
        );
        for frag in &self.body_xml_fragments {
            if frag == "__SECT1_BREAK_PLACEHOLDER__" {
                doc_xml.push_str(&sect1_xml);
            } else {
                doc_xml.push_str(frag);
            }
        }
        doc_xml.push_str(&format!(
            "<w:sectPr>{}{}<w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\"/>{}</w:sectPr></w:body></w:document>",
            sect_refs, cont_type, cols_xml
        ));
        pkg.update_part("word/document.xml", doc_xml.into_bytes())?;
        pkg.update_part("[Content_Types].xml", ct.serialize_xml())?;

        let zip_bytes = pkg.save()?;
        let mut docx = Docx::open_bytes(&zip_bytes)?;
        if self.has_dynamic_body_fields {
            let loaded;
            let fonts = match &self.field_fonts {
                Some(f) => f,
                None => {
                    loaded = TrueTypeFontRegistry::load_system_word_compatible_defaults();
                    &loaded
                }
            };
            docx.materialize_dynamic_fields(fonts)?;
        }
        Ok(docx)
    }
}

pub(crate) fn collect_diagram_specs_in_blocks(
    blocks: &[Block],
    out: &mut Vec<(String, Twip, Twip)>,
) {
    for b in blocks {
        match b {
            Block::Paragraph(p) => {
                let mut inspect_run = |r: &Run| {
                    for it in &r.items {
                        if let RunItem::Opaque(el) = it {
                            if el.qname == "w:drawing" || el.qname == "mc:AlternateContent" {
                                if let Some(ds) = docx4_model::extract_drawing_spec(el) {
                                    if let Some(dm) = ds.diagram_data_rel_id {
                                        out.push((dm, ds.width_twip, ds.height_twip));
                                    }
                                }
                            }
                        }
                    }
                };
                for n in &p.inlines {
                    match n {
                        InlineNode::Run(r) => inspect_run(r),
                        InlineNode::Inserted { runs, .. }
                        | InlineNode::Deleted { runs, .. }
                        | InlineNode::MovedFrom { runs, .. }
                        | InlineNode::MovedTo { runs, .. } => {
                            for r in runs {
                                inspect_run(r);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Block::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        collect_diagram_specs_in_blocks(&cell.blocks, out);
                    }
                }
            }
            Block::Sdt(sdt) => {
                collect_diagram_specs_in_blocks(&sdt.blocks, out);
            }
            Block::Opaque(_) => {}
        }
    }
}

pub(crate) fn detect_outline_lvl_for_toc(p: &Paragraph) -> Option<u8> {
    if let Some(ol) = p.props.outline_lvl {
        if ol < 9 {
            return Some(ol + 1);
        }
    }
    if let Some(sid) = &p.props.style_id {
        let low = sid.to_ascii_lowercase();
        if let Some(rest) = low.strip_prefix("heading") {
            if let Ok(n) = rest.trim().parse::<u8>() {
                if (1..=9).contains(&n) {
                    return Some(n);
                }
            }
        }
    }
    None
}

pub(crate) fn materialize_fields_in_block(block: &mut Block, fctx: &mut FieldEvalContext) -> bool {
    match block {
        Block::Paragraph(p) => materialize_fields_in_paragraph(p, fctx),
        Block::Table(t) => {
            let mut changed = false;
            for r in &mut t.rows {
                for c in &mut r.cells {
                    for cb in &mut c.blocks {
                        if materialize_fields_in_block(cb, fctx) {
                            changed = true;
                        }
                    }
                }
            }
            changed
        }
        Block::Sdt(sdt) => {
            let mut changed = false;
            for cb in &mut sdt.blocks {
                if materialize_fields_in_block(cb, fctx) {
                    changed = true;
                }
            }
            changed
        }
        Block::Opaque(_) => false,
    }
}

fn materialize_fields_in_paragraph(p: &mut Paragraph, fctx: &mut FieldEvalContext) -> bool {
    let mut changed = false;
    for node in &mut p.inlines {
        if let InlineNode::SimpleField(fld) = node {
            let pf = ParsedField::parse(&fld.instr);
            if matches!(
                pf.kind,
                FieldKind::Toc { .. }
                    | FieldKind::PageRef { .. }
                    | FieldKind::Ref { .. }
                    | FieldKind::NumPages
                    | FieldKind::SectionPages
                    | FieldKind::Index { .. }
                    | FieldKind::Citation { .. }
                    | FieldKind::Bibliography { .. }
                    | FieldKind::If { .. }
            ) {
                let cached = fld.plain_text();
                let eval = fctx.evaluate(&pf, Some(&cached));
                if !eval.is_empty() && eval != cached {
                    let template_props = fld
                        .children
                        .iter()
                        .find_map(|c| match c {
                            InlineNode::Run(r) => Some(r.props.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    let parts: Vec<&str> = eval.split('\n').collect();
                    let mut items = Vec::with_capacity(parts.len() * 2);
                    for (idx, line) in parts.iter().enumerate() {
                        if idx > 0 {
                            items.push(RunItem::Break(None));
                        }
                        items.push(RunItem::Text((*line).to_string()));
                    }
                    fld.children = vec![InlineNode::Run(Run {
                        attrs: Vec::new(),
                        props: template_props,
                        items,
                    })];
                    changed = true;
                }
            }
            continue;
        }
        if let InlineNode::Opaque(el) = node {
            if el.qname == "w:fldSimple" {
                let instr = el.attr("w:instr").unwrap_or("");
                let pf = ParsedField::parse(instr);
                if matches!(
                    pf.kind,
                    FieldKind::Toc { .. }
                        | FieldKind::PageRef { .. }
                        | FieldKind::Ref { .. }
                        | FieldKind::NumPages
                        | FieldKind::SectionPages
                        | FieldKind::Index { .. }
                        | FieldKind::Citation { .. }
                        | FieldKind::If { .. }
                ) {
                    let existing_runs = docx4_model::extract_child_runs_from_element(el);
                    let cached: String = existing_runs
                        .iter()
                        .flat_map(|r| r.items.iter())
                        .filter_map(|it| match it {
                            RunItem::Text(t) => Some(t.as_str()),
                            _ => None,
                        })
                        .collect();
                    let eval = fctx.evaluate(&pf, Some(&cached));
                    if !eval.is_empty() && eval != cached {
                        let template_rpr = el
                            .child_elements()
                            .find(|c| c.qname == "w:r")
                            .and_then(|r| r.child_elements().find(|rc| rc.qname == "w:rPr"))
                            .cloned();
                        let mut wr = docx4_xml::XmlElement::new("w:r");
                        if let Some(rpr) = template_rpr {
                            wr.children.push(docx4_xml::XmlNode::Element(rpr));
                        }
                        let parts: Vec<&str> = eval.split('\n').collect();
                        for (idx, line_str) in parts.iter().enumerate() {
                            if idx > 0 {
                                wr.children.push(docx4_xml::XmlNode::Element(
                                    docx4_xml::XmlElement::new("w:br"),
                                ));
                            }
                            let mut wt = docx4_xml::XmlElement::new("w:t");
                            wt.set_attr("xml:space", "preserve");
                            wt.children
                                .push(docx4_xml::XmlNode::Text((*line_str).to_string()));
                            wr.children.push(docx4_xml::XmlNode::Element(wt));
                        }
                        el.children = vec![docx4_xml::XmlNode::Element(wr)];
                        changed = true;
                    }
                }
            }
        }
    }
    changed
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}
