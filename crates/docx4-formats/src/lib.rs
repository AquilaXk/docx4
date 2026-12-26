// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bidirectional multi-format document converters for `docx4`: Flat OPC XML, WordML 2003,
//! RTF, HTML5/CSS, MHTML, GFM Markdown, ODT/FODT, LaTeX/MathML, JSON AST, and plain text.

#![forbid(unsafe_code)]

pub mod bibtex_tex_macros;
pub mod css_computed_cascade;
pub mod flat_opc;
pub mod html_css_enhanced;
mod html_mht;
pub mod ir;
pub mod json_ast;
mod latex_tex;
pub mod markdown_enhanced;
mod markdown_gfm;
mod odf;
pub mod odf_enhanced;
pub mod odf_rich;
mod odf_style_bridge;
pub mod rtf;
mod rtf_control_registry;
pub mod rtf_enhanced;
pub mod sheet_datasource;
pub mod txt_encoding;

/// Typed error returned by multi-format document import, export, and conversion APIs.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FormatError {
    Codec(String),
}

impl FormatError {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Codec(s) => s.as_str(),
        }
    }

    pub fn contains(&self, pat: &str) -> bool {
        self.as_str().contains(pat)
    }
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::error::Error for FormatError {}

impl From<FormatError> for String {
    fn from(e: FormatError) -> Self {
        e.to_string()
    }
}

impl From<String> for FormatError {
    fn from(s: String) -> Self {
        Self::Codec(s)
    }
}

impl From<&str> for FormatError {
    fn from(s: &str) -> Self {
        Self::Codec(s.to_string())
    }
}

impl From<docx4_omml::MathMlError> for FormatError {
    fn from(e: docx4_omml::MathMlError) -> Self {
        Self::Codec(e.to_string())
    }
}

use docx4_crypto::{decrypt_office_package, is_encrypted_office_package};
use docx4_docbin::{convert_doc_to_docx_bytes, convert_docx_to_doc_bytes};
use docx4_opc::{
    docx_zip_to_flat_opc_xml, docx_zip_to_wordml_2003_xml, flat_opc_xml_to_docx_zip,
    wordml_2003_xml_to_docx_zip,
};
use docx4_units::Twip;

pub use flat_opc::{
    docx_bytes_to_flat_opc_package, docx_bytes_to_flat_opc_xml, flat_opc_package_to_docx_bytes,
    flat_opc_xml_to_docx_bytes, flat_opc_xml_to_ir, ir_to_flat_opc_xml, parse_flat_opc_package,
    serialize_flat_opc_package, FlatOpcError, FlatOpcLimits, FlatOpcPackage, FlatOpcPart,
    FlatOpcPartPayload,
};
pub use html_css_enhanced::{
    export_docx_to_html5_enhanced, export_ir_to_html5_enhanced, import_html_with_limits,
    parse_css_rules_bounded, resolve_cascaded_css, validate_html_structure_limits, HtmlError,
    HtmlLimits,
};
pub use html_mht::{
    export_docx_to_html_bytes, export_docx_to_mht_bytes, import_html_bytes_to_docx,
    import_mht_bytes_to_docx,
};
pub use ir::{docx_bytes_to_ir, ir_to_docx_bytes, IntermediateDoc, IrBlock, IrCell, RichSpan};
pub use json_ast::{
    export_docx_to_json_ast_bytes, import_json_ast_bytes_to_docx, ir_to_json_value,
    json_value_to_ir, json_value_to_word_document, parse_json_bytes, parse_json_str,
    serialize_json_compact, serialize_json_pretty, word_document_to_json_value, JsonError,
    JsonLimits, JsonValue, JSON_AST_SCHEMA_VERSION,
};
pub use latex_tex::{
    export_docx_to_latex_bytes, export_docx_to_mathml_bytes, import_latex_bytes_to_docx,
    import_mathml_bytes_to_docx,
};
pub use markdown_enhanced::{
    export_docx_to_gfm_enhanced, import_markdown_with_limits, parse_gfm_enhanced,
    render_gfm_with_alignments, GfmColumnAlign, MarkdownError, MarkdownLimits, ParsedGfmDocument,
};
pub use markdown_gfm::{
    export_docx_to_markdown_bytes, import_markdown_bytes_to_docx, parse_markdown_with_source_lines,
    render_ir_to_markdown,
};
pub use odf::{
    export_docx_to_encrypted_odt_bytes, export_docx_to_fodt_xml, export_docx_to_odt_bytes,
    import_fodt_xml_to_docx, import_odt_bytes_to_docx,
};
pub use odf_enhanced::{
    export_docx_to_odt_enhanced, import_odt_with_limits, parse_odf_meta_xml, parse_odt_enhanced,
    OdfError, OdfLimits, OdfMetadata, ParsedOdfPackage,
};
pub use odf_rich::{
    export_docx_to_odt_rich, format_odf_draw_transform, import_odt_rich_to_docx,
    parse_odf_draw_transform,
};
pub use rtf::{export_docx_to_rtf_bytes, import_rtf_bytes_to_docx};
pub use rtf_enhanced::{
    export_docx_to_rtf_enhanced, export_ir_to_rtf_enhanced, fcharset_to_codepage,
    import_rtf_with_limits, parse_rtf_document, parse_rtf_to_ir, ParsedRtfDocument, RtfAnnotation,
    RtfBoxStyle, RtfError, RtfFontDef, RtfLimits,
};
pub use sheet_datasource::{
    parse_delimited_sheet, read_ods_sheets, read_xlsx_sheets, serialize_delimited_sheet,
    write_ods_single_sheet, write_xlsx_single_sheet, TabularSheet,
};
pub use txt_encoding::{
    decode_plain_text_bytes, decode_plain_text_strict, decode_with_encoding, encode_with_encoding,
    export_docx_to_txt_bytes, export_docx_to_txt_with_options, import_txt_bytes_to_docx,
    import_txt_bytes_with_limits, sniff_text_encoding, sniff_text_encoding_detailed,
    str_display_width, wrap_plain_text_unicode, EncodingSniffResult, PlainTextExportOptions,
    PlainTextLimits, PlainTextTableStyle, TextEncoding,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocumentFormat {
    Docx,
    FlatOpc,
    WordMl2003,
    LegacyDoc,
    Odt,
    Fodt,
    Rtf,
    Html,
    Mht,
    Markdown,
    Latex,
    MathMl,
    PlainText,
    Csv,
    Tsv,
    Xlsx,
    Ods,
}

impl DocumentFormat {
    pub fn from_extension(ext_or_path: &str) -> Option<Self> {
        let lower = ext_or_path.trim().to_ascii_lowercase();
        let ext = lower.rsplit('.').next().unwrap_or(&lower);
        match ext {
            "docx" | "docm" | "dotx" | "dotm" => Some(Self::Docx),
            "fopc" | "flatopc" => Some(Self::FlatOpc),
            "xml" => Some(Self::WordMl2003),
            "doc" | "dot" => Some(Self::LegacyDoc),
            "odt" | "ott" => Some(Self::Odt),
            "fodt" => Some(Self::Fodt),
            "rtf" => Some(Self::Rtf),
            "html" | "htm" | "xhtml" => Some(Self::Html),
            "mht" | "mhtml" => Some(Self::Mht),
            "md" | "markdown" => Some(Self::Markdown),
            "tex" | "latex" => Some(Self::Latex),
            "mml" | "mathml" => Some(Self::MathMl),
            "txt" | "text" => Some(Self::PlainText),
            "csv" => Some(Self::Csv),
            "tsv" => Some(Self::Tsv),
            "xlsx" => Some(Self::Xlsx),
            "ods" => Some(Self::Ods),
            _ => None,
        }
    }
}

pub fn sniff_document_format(bytes: &[u8]) -> DocumentFormat {
    let _page_default = Twip(12240);
    if bytes.starts_with(b"PK\x03\x04") {
        if let Ok(entries) = ir::unpack_zip_entries(bytes) {
            if let Some(mt) = entries.get("mimetype") {
                let mts = String::from_utf8_lossy(mt);
                if mts.contains("opendocument.spreadsheet") {
                    return DocumentFormat::Ods;
                }
                if mts.contains("opendocument.text") {
                    return DocumentFormat::Odt;
                }
            }
            if entries.contains_key("xl/workbook.xml") {
                return DocumentFormat::Xlsx;
            }
            if entries.contains_key("content.xml") {
                return DocumentFormat::Odt;
            }
        }
        return DocumentFormat::Docx;
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        if is_encrypted_office_package(bytes) {
            return DocumentFormat::Docx;
        }
        return DocumentFormat::LegacyDoc;
    }
    let head_len = bytes.len().min(2048);
    let head = String::from_utf8_lossy(&bytes[..head_len]);
    let trimmed = head.trim_start_matches('\u{FEFF}').trim_start();
    if trimmed.starts_with("{\\rtf") {
        return DocumentFormat::Rtf;
    }
    if trimmed.contains("MIME-Version:")
        && trimmed.to_ascii_lowercase().contains("multipart/related")
    {
        return DocumentFormat::Mht;
    }
    if trimmed.contains("<pkg:package") {
        return DocumentFormat::FlatOpc;
    }
    if trimmed.contains("<w:wordDocument")
        || trimmed.contains("<?mso-application progid=\"Word.Document\"")
    {
        return DocumentFormat::WordMl2003;
    }
    if trimmed.contains("<office:document") {
        return DocumentFormat::Fodt;
    }
    if trimmed.starts_with("<math")
        || trimmed.contains("<m:math")
        || (trimmed.starts_with("<?xml") && trimmed.contains("<math"))
    {
        return DocumentFormat::MathMl;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("<!doctype html") || lower.starts_with("<html") || lower.contains("<body")
    {
        return DocumentFormat::Html;
    }
    if trimmed.contains("\\documentclass") || trimmed.contains("\\begin{document}") {
        return DocumentFormat::Latex;
    }
    if trimmed.starts_with("# ") || trimmed.starts_with("## ") || trimmed.starts_with("---\n") {
        return DocumentFormat::Markdown;
    }
    DocumentFormat::PlainText
}

pub fn import_to_docx_bytes(
    input_bytes: &[u8],
    explicit_format: Option<DocumentFormat>,
    password: Option<&str>,
) -> Result<Vec<u8>, crate::FormatError> {
    import_to_docx_bytes_inner(input_bytes, explicit_format, password)
        .map_err(crate::FormatError::from)
}

fn import_to_docx_bytes_inner(
    input_bytes: &[u8],
    explicit_format: Option<DocumentFormat>,
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    let fmt = explicit_format.unwrap_or_else(|| sniff_document_format(input_bytes));
    match fmt {
        DocumentFormat::Docx => {
            if is_encrypted_office_package(input_bytes) {
                let pw = password
                    .ok_or_else(|| "Encrypted Office package requires password".to_string())?;
                decrypt_office_package(input_bytes, pw).map_err(|e| format!("Decrypt error: {}", e))
            } else {
                Ok(input_bytes.to_vec())
            }
        }
        DocumentFormat::FlatOpc => flat_opc_xml_to_docx_zip(input_bytes)
            .map_err(|e| format!("FlatOPC import error: {:?}", e)),
        DocumentFormat::WordMl2003 => wordml_2003_xml_to_docx_zip(input_bytes)
            .map_err(|e| format!("WordML 2003 import error: {:?}", e)),
        DocumentFormat::LegacyDoc => convert_doc_to_docx_bytes(input_bytes, password)
            .map_err(|e| format!("Legacy .doc import error: {:?}", e)),
        DocumentFormat::Odt => {
            import_odt_bytes_to_docx(input_bytes, password).map_err(String::from)
        }
        DocumentFormat::Fodt => import_fodt_xml_to_docx(input_bytes).map_err(String::from),
        DocumentFormat::Rtf => import_rtf_bytes_to_docx(input_bytes).map_err(String::from),
        DocumentFormat::Html => import_html_bytes_to_docx(input_bytes).map_err(String::from),
        DocumentFormat::Mht => import_mht_bytes_to_docx(input_bytes).map_err(String::from),
        DocumentFormat::Markdown => {
            import_markdown_bytes_to_docx(input_bytes).map_err(String::from)
        }
        DocumentFormat::Latex => import_latex_bytes_to_docx(input_bytes).map_err(String::from),
        DocumentFormat::MathMl => import_mathml_bytes_to_docx(input_bytes).map_err(String::from),
        DocumentFormat::PlainText => import_txt_bytes_to_docx(input_bytes).map_err(String::from),
        DocumentFormat::Csv => sheet_to_docx_bytes(&parse_delimited_sheet(input_bytes, ',', "CSV")),
        DocumentFormat::Tsv => {
            sheet_to_docx_bytes(&parse_delimited_sheet(input_bytes, '\t', "TSV"))
        }
        DocumentFormat::Xlsx => {
            let sheets = read_xlsx_sheets(input_bytes)?;
            let first = sheets.first().cloned().unwrap_or_default();
            sheet_to_docx_bytes(&first)
        }
        DocumentFormat::Ods => {
            let sheets = read_ods_sheets(input_bytes)?;
            let first = sheets.first().cloned().unwrap_or_default();
            sheet_to_docx_bytes(&first)
        }
    }
}

pub fn export_from_docx_bytes(
    docx_bytes: &[u8],
    target_format: DocumentFormat,
    password: Option<&str>,
) -> Result<Vec<u8>, crate::FormatError> {
    export_from_docx_bytes_inner(docx_bytes, target_format, password)
        .map_err(crate::FormatError::from)
}

fn export_from_docx_bytes_inner(
    docx_bytes: &[u8],
    target_format: DocumentFormat,
    password: Option<&str>,
) -> Result<Vec<u8>, String> {
    match target_format {
        DocumentFormat::Docx => Ok(docx_bytes.to_vec()),
        DocumentFormat::FlatOpc => docx_zip_to_flat_opc_xml(docx_bytes)
            .map_err(|e| format!("FlatOPC export error: {:?}", e)),
        DocumentFormat::WordMl2003 => docx_zip_to_wordml_2003_xml(docx_bytes)
            .map_err(|e| format!("WordML 2003 export error: {:?}", e)),
        DocumentFormat::Odt => {
            if let Some(pw) = password {
                export_docx_to_encrypted_odt_bytes(docx_bytes, pw).map_err(String::from)
            } else {
                export_docx_to_odt_bytes(docx_bytes).map_err(String::from)
            }
        }
        DocumentFormat::Fodt => export_docx_to_fodt_xml(docx_bytes).map_err(String::from),
        DocumentFormat::Rtf => export_docx_to_rtf_bytes(docx_bytes).map_err(String::from),
        DocumentFormat::Html => export_docx_to_html_bytes(docx_bytes).map_err(String::from),
        DocumentFormat::Mht => export_docx_to_mht_bytes(docx_bytes).map_err(String::from),
        DocumentFormat::Markdown => export_docx_to_markdown_bytes(docx_bytes).map_err(String::from),
        DocumentFormat::Latex => export_docx_to_latex_bytes(docx_bytes).map_err(String::from),
        DocumentFormat::MathMl => export_docx_to_mathml_bytes(docx_bytes).map_err(String::from),
        DocumentFormat::PlainText => {
            export_docx_to_txt_bytes(docx_bytes, TextEncoding::Utf8).map_err(String::from)
        }
        DocumentFormat::Csv => {
            let sheet = first_table_as_sheet(docx_bytes)?;
            Ok(serialize_delimited_sheet(&sheet, ','))
        }
        DocumentFormat::Tsv => {
            let sheet = first_table_as_sheet(docx_bytes)?;
            Ok(serialize_delimited_sheet(&sheet, '\t'))
        }
        DocumentFormat::Xlsx => {
            let sheet = first_table_as_sheet(docx_bytes)?;
            Ok(write_xlsx_single_sheet(&sheet))
        }
        DocumentFormat::Ods => {
            let sheet = first_table_as_sheet(docx_bytes)?;
            Ok(write_ods_single_sheet(&sheet))
        }
        DocumentFormat::LegacyDoc => convert_docx_to_doc_bytes(docx_bytes)
            .map_err(|e| format!("Legacy .doc export error: {e}")),
    }
}

pub fn convert_document_bytes(
    input_bytes: &[u8],
    source_format: Option<DocumentFormat>,
    target_format: DocumentFormat,
    in_password: Option<&str>,
    out_password: Option<&str>,
) -> Result<Vec<u8>, crate::FormatError> {
    convert_document_bytes_inner(
        input_bytes,
        source_format,
        target_format,
        in_password,
        out_password,
    )
    .map_err(crate::FormatError::from)
}

fn convert_document_bytes_inner(
    input_bytes: &[u8],
    source_format: Option<DocumentFormat>,
    target_format: DocumentFormat,
    in_password: Option<&str>,
    out_password: Option<&str>,
) -> Result<Vec<u8>, String> {
    let docx = import_to_docx_bytes(input_bytes, source_format, in_password)?;
    export_from_docx_bytes(&docx, target_format, out_password).map_err(String::from)
}

fn sheet_to_docx_bytes(sheet: &TabularSheet) -> Result<Vec<u8>, String> {
    let mut ir = IntermediateDoc::default();
    if !sheet.name.is_empty() {
        ir.title = Some(sheet.name.clone());
    }
    let cols = sheet
        .headers
        .len()
        .max(sheet.rows.first().map(|r| r.len()).unwrap_or(0))
        .max(1);
    let mut rows = Vec::new();
    if !sheet.headers.is_empty() {
        rows.push(
            sheet
                .headers
                .iter()
                .map(|h| IrCell {
                    col_span: 1,
                    is_header: true,
                    paragraphs: vec![vec![RichSpan {
                        text: h.clone(),
                        bold: true,
                        ..RichSpan::default()
                    }]],
                })
                .collect(),
        );
    }
    for r in &sheet.rows {
        let mut cells = Vec::with_capacity(cols);
        for ci in 0..cols {
            let v = r.get(ci).cloned().unwrap_or_default();
            cells.push(IrCell {
                col_span: 1,
                is_header: false,
                paragraphs: vec![vec![RichSpan {
                    text: v,
                    ..RichSpan::default()
                }]],
            });
        }
        rows.push(cells);
    }
    let col_w = (9000 / (cols as i32)).max(720);
    ir.blocks.push(IrBlock::Table {
        col_widths_twip: vec![col_w; cols],
        rows,
        header_rows: usize::from(!sheet.headers.is_empty()),
        source_lines: None,
    });
    ir_to_docx_bytes(&ir).map_err(String::from)
}

fn first_table_as_sheet(docx_bytes: &[u8]) -> Result<TabularSheet, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    for blk in &ir.blocks {
        if let IrBlock::Table { rows, .. } = blk {
            let mut str_rows: Vec<Vec<String>> = Vec::new();
            for r in rows {
                let mut sr = Vec::with_capacity(r.len());
                for c in r {
                    let mut txt = String::new();
                    for (pi, ps) in c.paragraphs.iter().enumerate() {
                        if pi > 0 {
                            txt.push(' ');
                        }
                        for sp in ps {
                            txt.push_str(&sp.text);
                        }
                    }
                    sr.push(txt);
                }
                str_rows.push(sr);
            }
            if str_rows.is_empty() {
                return Ok(TabularSheet::default());
            }
            return Ok(TabularSheet {
                name: ir.title.unwrap_or_else(|| "Sheet1".to_string()),
                headers: str_rows[0].clone(),
                rows: str_rows[1..].to_vec(),
            });
        }
    }
    Ok(TabularSheet::default())
}

pub fn parse_auxiliary_format_metadata(
    bibtex_src: &str,
    odf_styles_xml: Option<&docx4_xml::XmlElement>,
    rtf_ctrl: &str,
) -> (
    Vec<crate::bibtex_tex_macros::BibTexEntry>,
    Option<crate::odf_style_bridge::OdfStyleCatalog>,
    Option<crate::rtf_control_registry::RtfControlSpec>,
) {
    let bib = crate::bibtex_tex_macros::parse_bibtex_database(bibtex_src);
    let odf = odf_styles_xml.map(crate::odf_style_bridge::from_odf_styles_root);
    let rtf = crate::rtf_control_registry::lookup_rtf_control_spec(rtf_ctrl);
    (bib, odf, rtf)
}
