use crate::differential_corpus_grader::tier_label;
use crate::observation_evidence_registry::annotate_report_with_evidence;
use crate::{ValidationReport, WordConformanceTier};
use std::collections::BTreeMap;

pub fn format_github_actions_annotations(artifact_path: &str, rep: &ValidationReport) -> String {
    let mut out = String::new();
    for f in &rep.findings {
        let level = match f.tier {
            WordConformanceTier::OpenRefusedFatal | WordConformanceTier::EditRefusedCorrupt => {
                "error"
            }
            WordConformanceTier::ContentLoss | WordConformanceTier::Warning => "warning",
            WordConformanceTier::Clean => "notice",
        };
        let part_label = f.part.as_deref().unwrap_or("package");
        out.push_str(&format!(
            "::{} file={},title={} ({})::[{}] {}\n",
            level,
            sanitize_gha_param(artifact_path),
            f.code,
            sanitize_gha_param(part_label),
            tier_label(f.tier),
            sanitize_gha_msg(&f.detail)
        ));
    }
    out
}

fn sanitize_gha_param(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
        .replace(':', "%3A")
        .replace(',', "%2C")
}

fn sanitize_gha_msg(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

pub fn format_markdown_evidence_report(title: &str, rep: &ValidationReport) -> String {
    let evidence = annotate_report_with_evidence(rep);
    let mut md = format!(
        "# {}\n\n- Worst Conformance Tier: **{}**\n- Word Editable Without Corruption Banner: **{}**\n- Total Findings: **{}**\n\n",
        title,
        tier_label(rep.worst_tier),
        rep.is_word_editable_clean(),
        rep.findings.len()
    );

    if evidence.is_empty() {
        md.push_str(
            "All structural, semantic, relationship, and media admission checks passed cleanly.\n",
        );
        return md;
    }

    let mut by_subsystem: BTreeMap<&'static str, usize> = BTreeMap::new();
    for ev in &evidence {
        *by_subsystem.entry(ev.subsystem).or_insert(0) += 1;
    }

    md.push_str("## Subsystem Breakdown\n\n| Subsystem | Count |\n| :--- | ---: |\n");
    for (sub, cnt) in &by_subsystem {
        md.push_str(&format!("| `{}` | {} |\n", sub, cnt));
    }

    md.push_str("\n## Annotated Findings\n\n| Code | Tier | Part | Standard Clause | Detail |\n| :--- | :--- | :--- | :--- | :--- |\n");
    for ev in &evidence {
        let p = ev.part.as_deref().unwrap_or("-");
        md.push_str(&format!(
            "| `{}` | `{}` | `{}` | {} | {} |\n",
            ev.code,
            tier_label(ev.observed_tier),
            escape_md_pipe(p),
            escape_md_pipe(ev.standard_clause),
            escape_md_pipe(&ev.detail)
        ));
    }

    md
}

fn escape_md_pipe(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

pub fn format_compact_terminal_summary(artifact_label: &str, rep: &ValidationReport) -> String {
    let mut tier_counts = [0usize; 5];
    for f in &rep.findings {
        let idx = match f.tier {
            WordConformanceTier::Clean => 0,
            WordConformanceTier::Warning => 1,
            WordConformanceTier::ContentLoss => 2,
            WordConformanceTier::EditRefusedCorrupt => 3,
            WordConformanceTier::OpenRefusedFatal => 4,
        };
        tier_counts[idx] += 1;
    }

    format!(
        "{}: tier={} editable={} findings={} (fatal={}, corrupt={}, loss={}, warn={})",
        artifact_label,
        tier_label(rep.worst_tier),
        rep.is_word_editable_clean(),
        rep.findings.len(),
        tier_counts[4],
        tier_counts[3],
        tier_counts[2],
        tier_counts[1]
    )
}
