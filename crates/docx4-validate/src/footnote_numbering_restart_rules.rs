use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteNumberingScheduleAudit {
    pub footnote_custom_marks: usize,
    pub endnote_custom_marks: usize,
    pub section_restart_overrides: usize,
    pub custom_start_numbers: Vec<i64>,
}

pub fn validate_note_numbering_schedules(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> NoteNumberingScheduleAudit {
    let mut audit = NoteNumberingScheduleAudit::default();

    if let Some(doc_bytes) = pkg.part_bytes("word/document.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(doc_bytes, xml_limits) {
            walk_body_note_marks_and_restarts(&doc.root, "word/document.xml", &mut audit, rep);
        }
    }

    if let Some(set_bytes) = pkg.part_bytes("word/settings.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(set_bytes, xml_limits) {
            inspect_global_note_numbering_settings(&doc.root, "word/settings.xml", &mut audit, rep);
        }
    }

    audit
}

fn walk_body_note_marks_and_restarts(
    root: &XmlElement,
    part_name: &str,
    audit: &mut NoteNumberingScheduleAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        match el.local_name() {
            "footnoteReference" => {
                if is_custom_mark_follows(el) {
                    audit.footnote_custom_marks += 1;
                }
            }
            "endnoteReference" => {
                if is_custom_mark_follows(el) {
                    audit.endnote_custom_marks += 1;
                }
            }
            "footnotePr" | "endnotePr" => {
                audit.section_restart_overrides += 1;
                inspect_note_pr_num_start(el, part_name, audit, rep);
            }
            _ => {}
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn is_custom_mark_follows(el: &XmlElement) -> bool {
    el.attr("w:customMarkFollows")
        .or_else(|| el.attr_by_local("customMarkFollows"))
        .map(|v| !matches!(v, "0" | "false" | "off"))
        .unwrap_or(false)
}

fn inspect_global_note_numbering_settings(
    root: &XmlElement,
    part_name: &str,
    audit: &mut NoteNumberingScheduleAudit,
    rep: &mut ValidationReport,
) {
    for c in root.child_elements() {
        if matches!(c.local_name(), "footnotePr" | "endnotePr") {
            inspect_note_pr_num_start(c, part_name, audit, rep);
        }
    }
}

fn inspect_note_pr_num_start(
    npr: &XmlElement,
    part_name: &str,
    audit: &mut NoteNumberingScheduleAudit,
    rep: &mut ValidationReport,
) {
    for c in npr.child_elements() {
        if c.local_name() == "numStart" {
            if let Some(raw) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                match raw.parse::<i64>() {
                    Ok(v) if (1..=32_767).contains(&v) => {
                        audit.custom_start_numbers.push(v);
                    }
                    _ => {
                        rep.push(
                            "NOTE_NUMSTART_OUT_OF_RANGE",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "{} w:numStart val='{}' outside [1..32767]",
                                npr.local_name(),
                                raw
                            ),
                        );
                    }
                }
            }
        }
    }
}
