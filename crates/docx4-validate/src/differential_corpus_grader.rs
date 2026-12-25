use crate::contracts::validate_docx_with_profile;
use crate::{validate_docx_bytes, ValidationProfile, ValidationReport, WordConformanceTier};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationVectorExpectation {
    pub vector_name: String,
    pub expected_tier: WordConformanceTier,
    pub required_finding_prefix: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationVectorOutcome {
    pub vector_name: String,
    pub expected_tier: WordConformanceTier,
    pub observed_tier: WordConformanceTier,
    pub exact_tier_match: bool,
    pub editability_boundary_match: bool,
    pub prefix_matched: bool,
    pub finding_codes: Vec<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfusionMatrix5x5 {
    pub cells: [[usize; 5]; 5],
}

impl ConfusionMatrix5x5 {
    pub fn record(&mut self, expected: WordConformanceTier, observed: WordConformanceTier) {
        let r = tier_index(expected);
        let c = tier_index(observed);
        self.cells[r][c] += 1;
    }

    pub(crate) fn total_samples(&self) -> usize {
        let mut s = 0usize;
        for row in &self.cells {
            for &v in row {
                s += v;
            }
        }
        s
    }

    pub fn exact_diagonal_matches(&self) -> usize {
        (0..5).map(|i| self.cells[i][i]).sum()
    }

    pub fn exact_accuracy_per_mille(&self) -> u32 {
        let tot = self.total_samples();
        if tot == 0 {
            return 1000;
        }
        ((self.exact_diagonal_matches() as u64 * 1000) / tot as u64) as u32
    }
}

fn tier_index(t: WordConformanceTier) -> usize {
    match t {
        WordConformanceTier::Clean => 0,
        WordConformanceTier::Warning => 1,
        WordConformanceTier::ContentLoss => 2,
        WordConformanceTier::EditRefusedCorrupt => 3,
        WordConformanceTier::OpenRefusedFatal => 4,
    }
}

pub(crate) fn tier_label(t: WordConformanceTier) -> &'static str {
    match t {
        WordConformanceTier::Clean => "Clean",
        WordConformanceTier::Warning => "Warning",
        WordConformanceTier::ContentLoss => "ContentLoss",
        WordConformanceTier::EditRefusedCorrupt => "EditRefusedCorrupt",
        WordConformanceTier::OpenRefusedFatal => "OpenRefusedFatal",
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CorpusBatchGradeSummary {
    pub total_documents: usize,
    pub tier_histogram: BTreeMap<&'static str, usize>,
    pub code_histogram: BTreeMap<&'static str, usize>,
    pub confusion: ConfusionMatrix5x5,
    pub outcomes: Vec<CalibrationVectorOutcome>,
}

pub fn grade_calibration_corpus(
    samples: &[(CalibrationVectorExpectation, &[u8])],
    profile: Option<ValidationProfile>,
) -> CorpusBatchGradeSummary {
    let mut summary = CorpusBatchGradeSummary {
        total_documents: samples.len(),
        ..CorpusBatchGradeSummary::default()
    };

    for (exp, bytes) in samples {
        let rep: ValidationReport = match profile {
            Some(p) => validate_docx_with_profile(bytes, p),
            None => validate_docx_bytes(bytes),
        };
        let obs = rep.worst_tier;
        summary.confusion.record(exp.expected_tier, obs);
        *summary.tier_histogram.entry(tier_label(obs)).or_insert(0) += 1;

        let mut codes = Vec::with_capacity(rep.findings.len());
        for f in &rep.findings {
            codes.push(f.code);
            *summary.code_histogram.entry(f.code).or_insert(0) += 1;
        }

        let exp_editable = exp.expected_tier <= WordConformanceTier::Warning;
        let obs_editable = obs <= WordConformanceTier::Warning;
        let prefix_ok = match &exp.required_finding_prefix {
            Some(pfx) => codes.iter().any(|c| c.starts_with(pfx.as_str())),
            None => true,
        };

        summary.outcomes.push(CalibrationVectorOutcome {
            vector_name: exp.vector_name.clone(),
            expected_tier: exp.expected_tier,
            observed_tier: obs,
            exact_tier_match: exp.expected_tier == obs,
            editability_boundary_match: exp_editable == obs_editable,
            prefix_matched: prefix_ok,
            finding_codes: codes,
        });
    }

    summary
}

pub fn format_grade_summary_tsv(summary: &CorpusBatchGradeSummary) -> String {
    let mut out =
        String::from("vector\texpected_tier\tobserved_tier\texact_match\teditable_match\tcodes\n");
    for item in &summary.outcomes {
        let joined = item.finding_codes.join(",");
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            item.vector_name,
            tier_label(item.expected_tier),
            tier_label(item.observed_tier),
            item.exact_tier_match,
            item.editability_boundary_match,
            joined
        ));
    }
    out
}

pub fn format_grade_summary_junit_xml(
    suite_name: &str,
    summary: &CorpusBatchGradeSummary,
) -> String {
    let failures = summary
        .outcomes
        .iter()
        .filter(|o| !o.exact_tier_match || !o.prefix_matched)
        .count();

    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuite name=\"{}\" tests=\"{}\" failures=\"{}\">\n",
        xml_escape_attr(suite_name),
        summary.total_documents,
        failures
    );

    for o in &summary.outcomes {
        xml.push_str(&format!(
            "  <testcase name=\"{}\" classname=\"docx4.validate\">",
            xml_escape_attr(&o.vector_name)
        ));
        if !o.exact_tier_match || !o.prefix_matched {
            xml.push_str(&format!(
                "<failure message=\"expected {:?}, got {:?} (codes: {})\"/>",
                o.expected_tier,
                o.observed_tier,
                o.finding_codes.join(",")
            ));
        }
        xml.push_str("</testcase>\n");
    }
    xml.push_str("</testsuite>\n");
    xml
}

fn xml_escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}
