use crate::differential_corpus_grader::tier_label;
use crate::observation_evidence_registry::annotate_report_with_evidence;
use crate::recognizer::{
    recognize_document_bytes, ContainerEnvelope, RecognitionVerdict, RecognizedFormat,
};
use crate::scan_streaming::validate_docx_package_streaming;
use crate::WordConformanceTier;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerTriageDossier {
    pub file_label: String,
    pub byte_length: usize,
    pub recognition: RecognitionVerdict,
    pub ooxml_word_candidate: bool,
    pub conformance_tier: Option<WordConformanceTier>,
    pub xml_events_scanned: usize,
    pub finding_count: usize,
    pub primary_clause_citations: Vec<&'static str>,
    pub recommended_pipeline: &'static str,
}

pub fn triage_document_buffer(
    file_label: &str,
    bytes: &[u8],
    strict_mode: bool,
) -> ContainerTriageDossier {
    let recognition = recognize_document_bytes(bytes);
    let is_word_zip = matches!(
        recognition.envelope,
        ContainerEnvelope::ZipArchive | ContainerEnvelope::Zip64Archive
    ) && matches!(
        recognition.format,
        RecognizedFormat::DocxTransitional
            | RecognizedFormat::DocxStrictIso29500
            | RecognizedFormat::DocmMacroEnabled
            | RecognizedFormat::DotxTemplate
            | RecognizedFormat::DotmMacroTemplate
    );

    let (tier_opt, events, f_count, clauses) = if is_word_zip {
        let (rep, metrics) = validate_docx_package_streaming(bytes, strict_mode);
        let evidence = annotate_report_with_evidence(&rep);
        let mut cls: Vec<&'static str> = evidence.iter().map(|e| e.standard_clause).collect();
        cls.dedup();
        (
            Some(rep.worst_tier),
            metrics.scanned_xml_events,
            rep.findings.len(),
            cls,
        )
    } else {
        (None, 0, 0, Vec::new())
    };

    let pipeline = select_recommended_pipeline(&recognition, tier_opt);

    ContainerTriageDossier {
        file_label: file_label.to_string(),
        byte_length: bytes.len(),
        recognition,
        ooxml_word_candidate: is_word_zip,
        conformance_tier: tier_opt,
        xml_events_scanned: events,
        finding_count: f_count,
        primary_clause_citations: clauses,
        recommended_pipeline: pipeline,
    }
}

pub(crate) fn select_recommended_pipeline(
    rec: &RecognitionVerdict,
    tier: Option<WordConformanceTier>,
) -> &'static str {
    if rec.encrypted {
        return "docx4-crypto::decrypt_office_package";
    }
    match rec.format {
        RecognizedFormat::DocxTransitional
        | RecognizedFormat::DocxStrictIso29500
        | RecognizedFormat::DocmMacroEnabled
        | RecognizedFormat::DotxTemplate
        | RecognizedFormat::DotmMacroTemplate => match tier {
            Some(WordConformanceTier::Clean) | Some(WordConformanceTier::Warning) => {
                "docx4::Docx::open"
            }
            Some(WordConformanceTier::ContentLoss)
            | Some(WordConformanceTier::EditRefusedCorrupt) => {
                "docx4-validate::execute_surgical_package_repair -> docx4::Docx::open"
            }
            Some(WordConformanceTier::OpenRefusedFatal) => "docx4-opc::OpcPackage::open_lenient",
            None => "docx4::Docx::open",
        },
        RecognizedFormat::FlatOpcXml | RecognizedFormat::WordMl2003Xml => {
            "docx4::Docx::open_any_bytes"
        }
        RecognizedFormat::WordBinary97To2003 | RecognizedFormat::WordBinary6Or95 => {
            "docx4-docbin::read_doc_binary"
        }
        RecognizedFormat::OffCryptoAgile | RecognizedFormat::OffCryptoStandard => {
            "docx4-crypto::decrypt_office_package"
        }
        RecognizedFormat::OdtOpenDocumentText => "docx4-formats::odf::import_odf",
        RecognizedFormat::OdsOpenDocumentSheet => "docx4-formats::sheets::read_ods",
        RecognizedFormat::XlsxWorkbook | RecognizedFormat::XlsmMacroWorkbook => {
            "docx4-formats::sheets::read_xlsx"
        }
        RecognizedFormat::Biff8XlsWorkbook => "docx4-formats::sheets::read_xls_biff8",
        RecognizedFormat::RtfDocument | RecognizedFormat::RtfOutlookLzfu => {
            "docx4-formats::rtf::import_rtf"
        }
        RecognizedFormat::HtmlDocument | RecognizedFormat::XhtmlDocument => {
            "docx4-formats::html::import_html"
        }
        RecognizedFormat::MimeMhtmlArchive | RecognizedFormat::UnixMboxStream => {
            "docx4-formats::mime::import_mhtml"
        }
        RecognizedFormat::MarkdownText | RecognizedFormat::PlainUtf8Text => {
            "docx4-formats::markdown::import_markdown"
        }
        RecognizedFormat::LatexSource | RecognizedFormat::BibtexDatabase => {
            "docx4-formats::latex::import_latex"
        }
        RecognizedFormat::PdfDocument => "docx4-pdf::reflow::import_pdf_to_word",
        _ => "media_or_non_word_asset",
    }
}

pub fn render_dossier_json(dossier: &ContainerTriageDossier) -> String {
    let tier_str = match dossier.conformance_tier {
        Some(t) => format!("\"{}\"", tier_label(t)),
        None => "null".to_string(),
    };
    let clauses_json: Vec<String> = dossier
        .primary_clause_citations
        .iter()
        .map(|c| format!("\"{}\"", escape_json_str(c)))
        .collect();

    format!(
        "{{\"file\":\"{}\",\"bytes\":{},\"format\":\"{:?}\",\"envelope\":\"{:?}\",\
\"encrypted\":{},\"has_macros\":{},\"confidence_pct\":{},\"ooxml_word\":{},\"tier\":{},\
\"xml_events\":{},\"findings\":{},\"clauses\":[{}],\"pipeline\":\"{}\"}}",
        escape_json_str(&dossier.file_label),
        dossier.byte_length,
        dossier.recognition.format,
        dossier.recognition.envelope,
        dossier.recognition.encrypted,
        dossier.recognition.has_macros,
        dossier.recognition.confidence_pct,
        dossier.ooxml_word_candidate,
        tier_str,
        dossier.xml_events_scanned,
        dossier.finding_count,
        clauses_json.join(","),
        escape_json_str(dossier.recommended_pipeline)
    )
}

pub fn render_batch_dossiers_tsv(dossiers: &[ContainerTriageDossier]) -> String {
    let mut out = String::from(
        "file\tbytes\tformat\tenvelope\tencrypted\tmacros\ttier\tfindings\tpipeline\n",
    );
    for d in dossiers {
        let t = d.conformance_tier.map(tier_label).unwrap_or("-");
        out.push_str(&format!(
            "{}\t{}\t{:?}\t{:?}\t{}\t{}\t{}\t{}\t{}\n",
            d.file_label,
            d.byte_length,
            d.recognition.format,
            d.recognition.envelope,
            d.recognition.encrypted,
            d.recognition.has_macros,
            t,
            d.finding_count,
            d.recommended_pipeline
        ));
    }
    out
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push(' '),
            other => out.push(other),
        }
    }
    out
}
