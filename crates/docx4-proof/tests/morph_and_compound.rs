// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_proof::custom_dic::CustomDictionary;
use docx4_proof::morph_analyzer::{CompoundPolicy, InflectionSpec, MorphAnalyzer};
use docx4_proof::pack_codec::{
    apply_delta_patch_to_custom_dic, DeltaEntry, DeltaOpKind, DictionaryDeltaPatch,
};
use docx4_proof::{ProofDiagnosticKind, ProofEngine};

const RICH_MORPH_AFF: &str = "\
SET UTF-8
FORBIDDENWORD !
NEEDAFFIX X
CIRCUMFIX C
ONLYINCOMPOUND c
COMPOUNDMIN 3
COMPOUNDBEGIN B
COMPOUNDMIDDLE M
COMPOUNDEND E
COMPOUNDFLAG Z
CHECKCOMPOUNDDUP
CHECKCOMPOUNDTRIPLE
KEEPCASE K

PFX U Y 1
PFX U 0 un .

PFX R N 1
PFX R 0 re .

PFX P Y 1
PFX P 0 ge/C .

SFX S Y 2
SFX S 0 s [^s]
SFX S 0 es s

SFX D Y 1
SFX D 0 ed .

SFX N Y 2
SFX N y iness/S y
SFX N 0 ness/S [^y]

SFX T Y 1
SFX T 0 t/C .
";

const RICH_MORPH_DIC: &str = "\
12
happy/USN po:adj
lock/URD po:verb
walk/DX po:verb
mach/PTX po:verb st:machen
badword/!
work/B
shop/E
mid/M
ball/Z
pass/Z
onlycmp/Bc
Berlin/K po:propn
";

#[test]
fn morph_cross_product_and_non_cross_product_affixes() {
    let analyzer = MorphAnalyzer::from_aff_dic(RICH_MORPH_AFF, RICH_MORPH_DIC);
    assert!(analyzer.is_valid_word("unhappys"));
    assert_eq!(
        analyzer.extract_stems("unhappys"),
        vec!["happy".to_string()]
    );
    assert!(analyzer.is_valid_word("relock"));
    assert!(analyzer.is_valid_word("locked"));
    assert!(analyzer.is_valid_word("unlocked"));
    assert!(!analyzer.is_valid_word("relocked"));
}

#[test]
fn morph_twofold_suffix_stripping_and_inflection_generation() {
    let analyzer = MorphAnalyzer::from_aff_dic(RICH_MORPH_AFF, RICH_MORPH_DIC);
    let analyses = analyzer.analyze("happinesses");
    assert!(!analyses.is_empty());
    assert_eq!(analyses[0].stem, "happy");
    assert_eq!(analyses[0].suffixes.len(), 2);
    assert!(!analyzer.is_valid_word("happinesss"));

    let spec = InflectionSpec {
        prefix_flag: Some('U' as u32),
        suffix_flag: Some('S' as u32),
        second_suffix_flag: None,
    };
    assert_eq!(
        analyzer.generate_form("happy", &spec),
        vec!["unhappys".to_string()]
    );
}

#[test]
fn morph_circumfix_requires_paired_prefix_and_suffix() {
    let analyzer = MorphAnalyzer::from_aff_dic(RICH_MORPH_AFF, RICH_MORPH_DIC);
    assert!(analyzer.is_valid_word("gemacht"));
    assert!(!analyzer.is_valid_word("gemach"));
    assert!(!analyzer.is_valid_word("macht"));
    assert!(!analyzer.is_valid_word("mach"));
    assert_eq!(
        analyzer.extract_stems("gemacht"),
        vec!["machen".to_string()]
    );
}

#[test]
fn morph_forbidden_needaffix_onlyincompound_and_keepcase_flags() {
    let analyzer = MorphAnalyzer::from_aff_dic(RICH_MORPH_AFF, RICH_MORPH_DIC);
    assert!(!analyzer.is_valid_word("badword"));
    assert!(!analyzer.is_valid_word("walk"));
    assert!(analyzer.is_valid_word("walked"));
    assert!(!analyzer.is_valid_word("onlycmp"));
    assert!(analyzer.is_valid_word("onlycmpshop"));
    assert!(analyzer.is_valid_word("Berlin"));
    assert!(!analyzer.is_valid_word("BERLIN"));

    let summary = analyzer.describe_stem_flags("onlycmp");
    assert!(summary.exists);
    assert!(summary.only_in_compound);
    assert!(summary.compound_begin);
    assert!(!summary.forbidden);
}

#[test]
fn morph_compound_positional_flags_dup_and_triple_guards() {
    let mut analyzer = MorphAnalyzer::from_aff_dic(RICH_MORPH_AFF, RICH_MORPH_DIC);
    assert_eq!(
        analyzer.split_compound("workshop"),
        Some(vec!["work".to_string(), "shop".to_string()])
    );
    assert_eq!(
        analyzer.split_compound("workmidshop"),
        Some(vec![
            "work".to_string(),
            "mid".to_string(),
            "shop".to_string()
        ])
    );
    assert_eq!(analyzer.split_compound("shopwork"), None);
    assert_eq!(analyzer.split_compound("ballball"), None);
    assert_eq!(analyzer.split_compound("passshop"), None);

    let mut relaxed = analyzer.policy();
    relaxed.check_compound_dup = false;
    analyzer.set_policy(relaxed);
    assert_eq!(
        analyzer.split_compound("ballball"),
        Some(vec!["ball".to_string(), "ball".to_string()])
    );
}

#[test]
fn morph_pos_query_and_bounded_dictionary_expansion() {
    let analyzer = MorphAnalyzer::from_aff_dic(RICH_MORPH_AFF, RICH_MORPH_DIC);
    assert_eq!(
        analyzer.query_pos_tags("unlocked"),
        vec!["verb".to_string()]
    );
    assert_eq!(analyzer.query_pos_tags("happy"), vec!["adj".to_string()]);
    assert_eq!(analyzer.query_pos_tags("Berlin"), vec!["propn".to_string()]);

    let expanded = analyzer.expand_dictionary_forms(8);
    assert!(expanded.len() <= 8);
    assert!(!expanded.contains(&"badword".to_string()));
    assert!(!expanded.contains(&"onlycmp".to_string()));
}

#[test]
fn custom_dic_utf16_bom_lid_filtering_and_delta_patch_lifecycle() {
    let mut dic = CustomDictionary::new();
    dic.add_word("Kubernetes");
    dic.add_word_for_lid(1033, "Colorize");
    dic.add_word_for_lid(2057, "Colourise");
    dic.ignore_all("TempToken");

    let encoded = dic.serialize_utf16le_with_bom();
    assert!(encoded.starts_with(&[0xFF, 0xFE]));
    let parsed = CustomDictionary::parse_bytes(&encoded);
    assert!(parsed.contains("kubernetes", None));
    assert!(parsed.contains("colorize", Some(1033)));
    assert!(!parsed.contains("colorize", Some(2057)));
    assert!(parsed.contains("colourise", Some(2057)));

    let patch = DictionaryDeltaPatch {
        base_locale: "en-US".to_string(),
        sequence: 1,
        entries: vec![
            DeltaEntry {
                op: DeltaOpKind::Add,
                locale: "en-US".to_string(),
                word: "GraphQL".to_string(),
                flags: String::new(),
            },
            DeltaEntry {
                op: DeltaOpKind::Remove,
                locale: "en-US".to_string(),
                word: "Colorize".to_string(),
                flags: String::new(),
            },
            DeltaEntry {
                op: DeltaOpKind::Ignore,
                locale: "*".to_string(),
                word: "EphemeralX".to_string(),
                flags: String::new(),
            },
        ],
    };
    let mut patched = parsed;
    let report = apply_delta_patch_to_custom_dic(&patch, &mut patched);
    assert_eq!((report.added, report.removed, report.ignored), (1, 1, 1));
    assert!(patched.contains("graphql", Some(1033)));
    assert!(!patched.contains("colorize", Some(1033)));
    assert!(patched.contains("ephemeralx", None));
}

#[test]
fn proof_engine_end_to_end_spelling_and_morphology() {
    let mut engine = ProofEngine::new();
    let diags = engine.check_paragraph("The qwick brown fox jumps.", "en-US");
    assert!(diags
        .iter()
        .any(|d| d.kind == ProofDiagnosticKind::Spelling && d.token == "qwick"));

    engine.custom_dic.add_word("qwick");
    let after_custom = engine.check_paragraph("The qwick brown fox jumps.", "en-US");
    assert!(after_custom.iter().all(|d| d.token != "qwick"));

    let morph = engine.analyze_morphology("documents", "en-US");
    assert!(!morph.is_empty());
    assert!(morph
        .iter()
        .any(|m| m.stem == "document" || m.stem == "documents"));

    let policy = CompoundPolicy::default();
    assert_eq!(policy.max_parts, 5);
}

#[test]
fn morph_case_normalization_and_compound_case_guard() {
    let mut analyzer = MorphAnalyzer::from_aff_dic(RICH_MORPH_AFF, RICH_MORPH_DIC);
    assert!(analyzer.is_valid_word("Happy"));
    assert!(analyzer.is_valid_word("HAPPY"));
    assert_eq!(analyzer.extract_stems("UNLOCKED"), vec!["lock".to_string()]);

    let mut policy = analyzer.policy();
    policy.check_compound_case = true;
    analyzer.set_policy(policy);
    assert!(analyzer.split_compound("workshop").is_some());
}

#[test]
fn proof_engine_apply_delta_patch_and_custom_delimiter() {
    let mut engine = ProofEngine::new();
    let patch = DictionaryDeltaPatch {
        base_locale: "en-US".to_string(),
        sequence: 4,
        entries: vec![DeltaEntry {
            op: DeltaOpKind::Add,
            locale: "en-US".to_string(),
            word: "DocxFourProof".to_string(),
            flags: String::new(),
        }],
    };
    let report = engine.apply_delta_patch(&patch);
    assert_eq!(report.added, 1);
    assert!(engine.custom_dic.contains("docxfourproof", Some(1033)));
    assert_eq!(
        engine.hyphenate_with_delimiter("document", "/"),
        "doc/u/ment"
    );
}
