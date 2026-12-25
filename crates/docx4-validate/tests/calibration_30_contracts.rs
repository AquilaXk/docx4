use docx4_validate::differential_corpus_grader::CalibrationVectorExpectation;
use docx4_validate::{
    annotate_report_with_evidence, format_grade_summary_junit_xml, format_grade_summary_tsv,
    grade_calibration_corpus, synthesize_all_30_word_calibration_vectors, validate_docx_bytes,
    verify_builtin_30_calibration_contracts, WordConformanceTier,
};

#[test]
fn all_thirty_empirical_word_calibration_vectors_match_exact_tiers() {
    let ver = verify_builtin_30_calibration_contracts();
    assert_eq!(ver.total_cases, 30);
    assert!(
        ver.failed_slugs.is_empty(),
        "calibration failures: {:?}",
        ver.failed_slugs
    );
    assert_eq!(ver.passed_cases, 30);
}

#[test]
fn differential_corpus_grader_computes_diagonal_confusion_matrix() {
    let cases = synthesize_all_30_word_calibration_vectors();
    let pairs: Vec<(CalibrationVectorExpectation, Vec<u8>)> = cases
        .into_iter()
        .map(|c| {
            (
                CalibrationVectorExpectation {
                    vector_name: c.slug.to_string(),
                    expected_tier: c.expected_tier,
                    required_finding_prefix: c.expected_code.map(|s| s.to_string()),
                },
                c.package_bytes,
            )
        })
        .collect();
    let refs: Vec<(CalibrationVectorExpectation, &[u8])> = pairs
        .iter()
        .map(|(e, b)| (e.clone(), b.as_slice()))
        .collect();

    let grade = grade_calibration_corpus(&refs, None);
    assert_eq!(grade.total_documents, 30);
    assert_eq!(grade.confusion.exact_diagonal_matches(), 30);
    assert_eq!(grade.confusion.exact_accuracy_per_mille(), 1000);

    let tsv = format_grade_summary_tsv(&grade);
    assert!(tsv.contains("00-control\tClean\tClean\ttrue\ttrue"));
    let junit = format_grade_summary_junit_xml("word-30-calibration", &grade);
    assert!(junit.contains("failures=\"0\""));
}

#[test]
fn observation_evidence_registry_annotates_clauses_and_symptoms() {
    let cases = synthesize_all_30_word_calibration_vectors();
    for c in &cases {
        let rep = validate_docx_bytes(&c.package_bytes);
        let ev = annotate_report_with_evidence(&rep);
        assert_eq!(ev.len(), rep.findings.len());
        for item in ev {
            assert!(!item.standard_clause.is_empty());
            assert!(!item.subsystem.is_empty());
            assert!(!item.word_desktop_symptom.is_empty());
        }
    }
}

#[test]
fn fallback_fractional_coordinates_stay_editable_warning_while_active_refuses_edit() {
    let cases = synthesize_all_30_word_calibration_vectors();
    let active = cases.iter().find(|c| c.id == 15).expect("case 15");
    let fallback = cases.iter().find(|c| c.id == 29).expect("case 29");

    let rep_active = validate_docx_bytes(&active.package_bytes);
    let rep_fb = validate_docx_bytes(&fallback.package_bytes);

    assert_eq!(
        rep_active.worst_tier,
        WordConformanceTier::EditRefusedCorrupt
    );
    assert!(!rep_active.is_word_editable_clean());
    assert_eq!(rep_fb.worst_tier, WordConformanceTier::Warning);
    assert!(rep_fb.is_word_editable_clean());
}
