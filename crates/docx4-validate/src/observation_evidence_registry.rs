use crate::{ValidationReport, WordConformanceTier};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepairCapability {
    AutoSurgicalDeterministic,
    StructuralPruneWithLoss,
    ManualInterventionRequired,
    UnrecoverableContainerFatal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservationContractSpec {
    pub code: &'static str,
    pub subsystem: &'static str,
    pub default_tier: WordConformanceTier,
    pub standard_clause: &'static str,
    pub word_desktop_symptom: &'static str,
    pub repair_capability: RepairCapability,
}

const OBSERVATION_CATALOG: &[ObservationContractSpec] = &[
    ObservationContractSpec {
        code: "ZIP_NOT_ARCHIVE",
        subsystem: "zip",
        default_tier: WordConformanceTier::OpenRefusedFatal,
        standard_clause: "ISO/IEC 29500-2 §8.1 / PKWARE APPNOTE 6.3.3",
        word_desktop_symptom: "Strict processor refuses open immediately with file format invalid dialog",
        repair_capability: RepairCapability::UnrecoverableContainerFatal,
    },
    ObservationContractSpec {
        code: "ZIP_DUP_ENTRY",
        subsystem: "zip",
        default_tier: WordConformanceTier::OpenRefusedFatal,
        standard_clause: "ISO/IEC 29500-2 §9.1.1.4",
        word_desktop_symptom: "Strict processor refuses open due to duplicate central-directory entry name",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "ZIP_CASE_COLLISION",
        subsystem: "zip",
        default_tier: WordConformanceTier::OpenRefusedFatal,
        standard_clause: "ISO/IEC 29500-2 §9.1.1.4 (ASCII case equivalence)",
        word_desktop_symptom: "Strict processor refuses open on ASCII case-colliding OPC part names",
        repair_capability: RepairCapability::ManualInterventionRequired,
    },
    ObservationContractSpec {
        code: "CT_MISSING",
        subsystem: "opc",
        default_tier: WordConformanceTier::OpenRefusedFatal,
        standard_clause: "ISO/IEC 29500-2 §10.1.2.1",
        word_desktop_symptom: "Strict processor refuses open when [Content_Types].xml is absent",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "CT_MAIN_TYPE_MISMATCH",
        subsystem: "opc",
        default_tier: WordConformanceTier::OpenRefusedFatal,
        standard_clause: "ISO/IEC 29500-1 §11.3.10",
        word_desktop_symptom:
            "Strict processor refuses open when main document ContentType is not wordprocessingml.main",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "CT_UNDECLARED_PART",
        subsystem: "opc",
        default_tier: WordConformanceTier::EditRefusedCorrupt,
        standard_clause: "ISO/IEC 29500-2 §10.1.2.2",
        word_desktop_symptom:
            "Strict processor displays unreadable content recovery prompt for unmapped part MIME",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "OPC_NO_MAIN_DOCUMENT",
        subsystem: "opc",
        default_tier: WordConformanceTier::OpenRefusedFatal,
        standard_clause: "ISO/IEC 29500-1 §11.3.10",
        word_desktop_symptom: "Strict processor refuses open when _rels/.rels has no officeDocument target",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "REL_DUP_ID",
        subsystem: "opc",
        default_tier: WordConformanceTier::EditRefusedCorrupt,
        standard_clause: "ISO/IEC 29500-2 §9.3.2.2 (xsd:ID uniqueness)",
        word_desktop_symptom: "Strict processor triggers repair banner on duplicate Relationship Id in .rels",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "REL_DANGLING_TARGET",
        subsystem: "opc",
        default_tier: WordConformanceTier::ContentLoss,
        standard_clause: "ISO/IEC 29500-2 §9.3.2",
        word_desktop_symptom:
            "Strict processor opens document while dropping missing media or sub-part content",
        repair_capability: RepairCapability::StructuralPruneWithLoss,
    },
    ObservationContractSpec {
        code: "XML_DTD_FORBIDDEN",
        subsystem: "xml",
        default_tier: WordConformanceTier::OpenRefusedFatal,
        standard_clause: "ISO/IEC 29500-1 §15.2 / OPC DTD prohibition",
        word_desktop_symptom: "Strict processor aborts XML parse immediately on DOCTYPE or ENTITY declaration",
        repair_capability: RepairCapability::UnrecoverableContainerFatal,
    },
    ObservationContractSpec {
        code: "XML_MALFORMED_REFERENCED",
        subsystem: "xml",
        default_tier: WordConformanceTier::OpenRefusedFatal,
        standard_clause: "W3C XML 1.0 (Fifth Edition) §2.1",
        word_desktop_symptom:
            "Strict processor refuses open with line/column XML syntax error on reachable story",
        repair_capability: RepairCapability::ManualInterventionRequired,
    },
    ObservationContractSpec {
        code: "XML_MALFORMED_UNREFERENCED",
        subsystem: "xml",
        default_tier: WordConformanceTier::Warning,
        standard_clause: "ISO/IEC 29500-2 §9.1 (lazy part loading)",
        word_desktop_symptom: "Strict processor opens cleanly because unreferenced archive XML is never parsed",
        repair_capability: RepairCapability::StructuralPruneWithLoss,
    },
    ObservationContractSpec {
        code: "SECT_HDRFTR_DANGLING_PART",
        subsystem: "wml_section",
        default_tier: WordConformanceTier::OpenRefusedFatal,
        standard_clause: "ISO/IEC 29500-1 §17.10.2 / §17.10.5",
        word_desktop_symptom:
            "Strict processor refuses open when sectPr headerReference/footerReference part is missing",
        repair_capability: RepairCapability::StructuralPruneWithLoss,
    },
    ObservationContractSpec {
        code: "FIELD_UNBALANCED_BEGIN",
        subsystem: "wml_fields",
        default_tier: WordConformanceTier::EditRefusedCorrupt,
        standard_clause: "ISO/IEC 29500-1 §17.16.18",
        word_desktop_symptom:
            "Strict processor reports corrupt field markers when w:fldChar begin lacks matching end",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "FIELD_UNBALANCED_END",
        subsystem: "wml_fields",
        default_tier: WordConformanceTier::EditRefusedCorrupt,
        standard_clause: "ISO/IEC 29500-1 §17.16.18",
        word_desktop_symptom: "Strict processor triggers unreadable content repair on orphan w:fldChar end",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "TABLE_TC_NO_PARAGRAPH",
        subsystem: "wml_table",
        default_tier: WordConformanceTier::Warning,
        standard_clause: "ISO/IEC 29500-1 §17.4.66",
        word_desktop_symptom:
            "Strict processor silently synthesizes empty paragraph on load; strict schema rejects",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "REV_DELTEXT_OUTSIDE_DEL",
        subsystem: "wml_revisions",
        default_tier: WordConformanceTier::Warning,
        standard_clause: "ISO/IEC 29500-1 §17.3.3.7",
        word_desktop_symptom:
            "Strict processor tolerates misplaced delText with minor revision display anomaly",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "REV_T_INSIDE_DEL",
        subsystem: "wml_revisions",
        default_tier: WordConformanceTier::Warning,
        standard_clause: "ISO/IEC 29500-1 §17.13.5.14",
        word_desktop_symptom: "Strict processor renders w:t inside w:del inconsistently across markup views",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "REV_MOVE_UNPAIRED",
        subsystem: "wml_revisions",
        default_tier: WordConformanceTier::ContentLoss,
        standard_clause: "ISO/IEC 29500-1 §17.13.5.22",
        word_desktop_symptom:
            "Strict processor downgrades unpaired move containers losing move-tracking linkage",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "DML_FRACTIONAL_COORD",
        subsystem: "dml",
        default_tier: WordConformanceTier::EditRefusedCorrupt,
        standard_clause: "ISO/IEC 29500-1 §20.1.10.16 (ST_Coordinate integer EMU)",
        word_desktop_symptom:
            "Strict processor refuses normal open on fractional EMU in active Choice; ignores in Fallback",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "DML_NEGATIVE_EXTENT",
        subsystem: "dml",
        default_tier: WordConformanceTier::EditRefusedCorrupt,
        standard_clause: "ISO/IEC 29500-1 §20.4.2.7 (ST_PositiveCoordinate)",
        word_desktop_symptom: "Strict processor shows unreadable content banner on negative wp:extent cx/cy",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "STYLE_BASEDON_CYCLE",
        subsystem: "wml_styles",
        default_tier: WordConformanceTier::EditRefusedCorrupt,
        standard_clause: "ISO/IEC 29500-1 §17.7.4.3",
        word_desktop_symptom:
            "Strict processor rejects cyclic w:basedOn inheritance graphs during style resolution",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "COMMENT_DUP_ID",
        subsystem: "wml_comments",
        default_tier: WordConformanceTier::EditRefusedCorrupt,
        standard_clause: "ISO/IEC 29500-1 §17.13.4.2",
        word_desktop_symptom: "Strict processor flags corrupt comments.xml when two w:comment nodes share w:id",
        repair_capability: RepairCapability::AutoSurgicalDeterministic,
    },
    ObservationContractSpec {
        code: "TIFF_IFD_LOOP",
        subsystem: "media_tiff",
        default_tier: WordConformanceTier::EditRefusedCorrupt,
        standard_clause: "TIFF 6.0 / ISO 12639 BigTIFF IFD chain acyclicity",
        word_desktop_symptom: "Cyclic TIFF IFD pointer hangs or aborts image decoder admission",
        repair_capability: RepairCapability::StructuralPruneWithLoss,
    },
    ObservationContractSpec {
        code: "OWNERSHIP_GLOSSARY_BOUNDARY_LEAK",
        subsystem: "ownership",
        default_tier: WordConformanceTier::ContentLoss,
        standard_clause: "ISO/IEC 29500-1 §17.12.5",
        word_desktop_symptom:
            "Cross-wired glossary/main support parts corrupt building-block formatting",
        repair_capability: RepairCapability::ManualInterventionRequired,
    },
    ObservationContractSpec {
        code: "VBA_IN_MACRO_FREE_CONTENT_TYPE",
        subsystem: "vba",
        default_tier: WordConformanceTier::OpenRefusedFatal,
        standard_clause: "[MS-DOCX] §2.1 Content Type macro gating",
        word_desktop_symptom: "Strict processor blocks opening .docx package containing vbaProject.bin",
        repair_capability: RepairCapability::StructuralPruneWithLoss,
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnotatedFindingEvidence {
    pub code: &'static str,
    pub subsystem: &'static str,
    pub observed_tier: WordConformanceTier,
    pub standard_clause: &'static str,
    pub word_desktop_symptom: &'static str,
    pub repair_capability: RepairCapability,
    pub part: Option<String>,
    pub detail: String,
}

pub fn lookup_observation_contract(code: &str) -> Option<&'static ObservationContractSpec> {
    OBSERVATION_CATALOG.iter().find(|spec| spec.code == code)
}

pub fn infer_clause_for_unlisted_code(
    code: &str,
) -> (&'static str, &'static str, RepairCapability) {
    if code.starts_with("ZIP_") {
        (
            "zip",
            "ISO/IEC 29500-2 §8 / PKWARE APPNOTE",
            RepairCapability::UnrecoverableContainerFatal,
        )
    } else if code.starts_with("OPC_") || code.starts_with("CT_") || code.starts_with("REL_") {
        (
            "opc",
            "ISO/IEC 29500-2 §9–§10",
            RepairCapability::AutoSurgicalDeterministic,
        )
    } else if code.starts_with("STRICT_") {
        (
            "strict_ooxml",
            "ISO/IEC 29500-1 Strict Conformance",
            RepairCapability::AutoSurgicalDeterministic,
        )
    } else if code.starts_with("MC_") {
        (
            "markup_compat",
            "ISO/IEC 29500-3 Markup Compatibility",
            RepairCapability::ManualInterventionRequired,
        )
    } else if code.starts_with("DML_") || code.starts_with("COLOR_") || code.starts_with("THEME_") {
        (
            "drawingml",
            "ISO/IEC 29500-1 §20.1–§20.4",
            RepairCapability::AutoSurgicalDeterministic,
        )
    } else if code.starts_with("CHART") || code.starts_with("SMARTART_") || code.starts_with("DGM_")
    {
        (
            "charts_diagrams",
            "ISO/IEC 29500-1 §21.2–§21.4 / [MS-ODRAWXML]",
            RepairCapability::ManualInterventionRequired,
        )
    } else if code.starts_with("OMML_") {
        (
            "math",
            "ISO/IEC 29500-1 §22.1 Office Math",
            RepairCapability::AutoSurgicalDeterministic,
        )
    } else if code.starts_with("TABLE_") {
        (
            "wml_table",
            "ISO/IEC 29500-1 §17.4 Tables",
            RepairCapability::AutoSurgicalDeterministic,
        )
    } else if code.starts_with("STYLE_") || code.starts_with("NUM_") {
        (
            "styles_numbering",
            "ISO/IEC 29500-1 §17.7 & §17.9",
            RepairCapability::AutoSurgicalDeterministic,
        )
    } else if code.starts_with("FIELD_")
        || code.starts_with("CITATION_")
        || code.starts_with("BIB_")
    {
        (
            "fields_bib",
            "ISO/IEC 29500-1 §17.16 & §22.6",
            RepairCapability::AutoSurgicalDeterministic,
        )
    } else if code.starts_with("TIFF_")
        || code.starts_with("MEDIA_")
        || code.starts_with("RASTER_")
        || code.starts_with("VECTOR_")
    {
        (
            "media",
            "ISO/IEC 29500-1 §15.2.14 Media Parts",
            RepairCapability::StructuralPruneWithLoss,
        )
    } else if code.starts_with("FONT_") {
        (
            "fonts",
            "ISO/IEC 29500-1 §17.8 Fonts & ODTTF",
            RepairCapability::StructuralPruneWithLoss,
        )
    } else {
        (
            "wml_core",
            "ISO/IEC 29500-1 §17 WordprocessingML",
            RepairCapability::ManualInterventionRequired,
        )
    }
}

pub fn annotate_report_with_evidence(rep: &ValidationReport) -> Vec<AnnotatedFindingEvidence> {
    let mut out = Vec::with_capacity(rep.findings.len());
    for f in &rep.findings {
        if let Some(spec) = lookup_observation_contract(f.code) {
            out.push(AnnotatedFindingEvidence {
                code: f.code,
                subsystem: spec.subsystem,
                observed_tier: f.tier,
                standard_clause: spec.standard_clause,
                word_desktop_symptom: spec.word_desktop_symptom,
                repair_capability: spec.repair_capability,
                part: f.part.clone(),
                detail: f.detail.clone(),
            });
        } else {
            let (sub, clause, cap) = infer_clause_for_unlisted_code(f.code);
            out.push(AnnotatedFindingEvidence {
                code: f.code,
                subsystem: sub,
                observed_tier: f.tier,
                standard_clause: clause,
                word_desktop_symptom: "Empirical ECMA-376 conformance diagnostic check triggered",
                repair_capability: cap,
                part: f.part.clone(),
                detail: f.detail.clone(),
            });
        }
    }
    out
}

pub fn catalog_registered_contracts() -> &'static [ObservationContractSpec] {
    OBSERVATION_CATALOG
}
