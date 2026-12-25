// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_proof::fuzzy_suggest::{
    double_metaphone, keyboard_weighted_distance, optimal_string_alignment,
    qwerty_substitution_cost, soundex, true_damerau_levenshtein, BkTree, FuzzySuggester,
    PhoneticIndex,
};
use docx4_proof::hyphen_trie::{
    CompactHyphenTrie, HyphenTrieConfig, PatternMergePolicy, SOFT_HYPHEN,
};
use docx4_proof::ProofEngine;

#[test]
fn true_damerau_levenshtein_differs_from_osa_and_satisfies_triangle_inequality() {
    assert_eq!(optimal_string_alignment("ca", "abc"), 3);
    assert_eq!(true_damerau_levenshtein("ca", "abc"), 2);
    assert_eq!(true_damerau_levenshtein("kitten", "sitting"), 3);
    assert_eq!(true_damerau_levenshtein("teh", "the"), 1);

    let triples = [
        ("ca", "ac", "abc"),
        ("algorithm", "algoritmh", "logarithm"),
        ("book", "back", "bake"),
    ];
    for (x, y, z) in triples {
        let d_xz = true_damerau_levenshtein(x, z);
        let d_xy = true_damerau_levenshtein(x, y);
        let d_yz = true_damerau_levenshtein(y, z);
        assert!(d_xz <= d_xy + d_yz);
    }
}

#[test]
fn soundex_handles_hw_collapsing_and_adjacent_digits() {
    assert_eq!(soundex("Robert"), "R163");
    assert_eq!(soundex("Rupert"), "R163");
    assert_eq!(soundex("Rubin"), "R150");
    assert_eq!(soundex("Ashcraft"), "A261");
    assert_eq!(soundex("Ashcroft"), "A261");
    assert_eq!(soundex("Tymczak"), "T522");
    assert_eq!(soundex("Pfister"), "P236");
}

#[test]
fn double_metaphone_produces_primary_and_alternate_keys() {
    assert_eq!(
        double_metaphone("knight").primary,
        double_metaphone("night").primary
    );
    assert_eq!(
        double_metaphone("phone").primary,
        double_metaphone("fone").primary
    );
    assert_eq!(
        double_metaphone("write").primary,
        double_metaphone("right").primary
    );

    let schmidt = double_metaphone("Schmidt");
    assert_ne!(schmidt.primary, schmidt.alternate);
    let smith = double_metaphone("Smith");
    assert_ne!(smith.primary, smith.alternate);
}

#[test]
fn phonetic_index_retrieves_soundalike_candidates() {
    let mut index = PhoneticIndex::new();
    for w in ["philosophy", "telephone", "knight", "algorithm", "station"] {
        assert!(index.insert(w));
    }
    assert!(!index.insert("KNIGHT"));
    assert_eq!(index.len(), 5);

    let hits = index.lookup("nite");
    assert!(hits.contains(&"knight".to_string()));
    let ph_hits = index.lookup("filosophy");
    assert!(ph_hits.contains(&"philosophy".to_string()));
}

#[test]
fn bk_tree_matches_exact_brute_force_metric_queries() {
    let vocab = [
        "document",
        "documents",
        "documented",
        "paragraph",
        "pagination",
        "algorithm",
        "logarithm",
        "hyphenation",
        "presentation",
        "spreadsheet",
        "book",
        "books",
        "cook",
        "look",
        "cake",
        "bake",
        "make",
        "take",
    ];
    let mut tree = BkTree::new();
    assert_eq!(tree.insert_batch(vocab), vocab.len());
    assert!(!tree.insert("DOCUMENT"));
    assert!(tree.max_depth() >= 2);

    let query = "algoritm";
    let radius = 2usize;
    let bk_hits = tree.search(query, radius);
    let mut brute: Vec<(usize, String)> = vocab
        .iter()
        .map(|w| (true_damerau_levenshtein(query, w), (*w).to_string()))
        .filter(|(d, _)| *d <= radius)
        .collect();
    brute.sort();

    let got: Vec<(usize, String)> = bk_hits.into_iter().map(|h| (h.distance, h.term)).collect();
    assert_eq!(got, brute);
    assert_eq!(tree.nearest_k("bok", 2, 2).len(), 2);
}

#[test]
fn qwerty_adjacency_ranks_nearby_key_typos_above_distant_keys() {
    assert!(qwerty_substitution_cost('w', 'q') < qwerty_substitution_cost('w', 'm'));
    assert!(qwerty_substitution_cost('e', 'r') < qwerty_substitution_cost('e', 'p'));
    assert!(
        keyboard_weighted_distance("qord", "word") < keyboard_weighted_distance("mord", "word")
    );
    assert!(keyboard_weighted_distance("teh", "the") < 100);
}

#[test]
fn fuzzy_suggester_ranks_keyboard_and_phonetic_matches_first() {
    let mut suggester = FuzzySuggester::new();
    for w in [
        "word",
        "cord",
        "mord",
        "philosophy",
        "document",
        "algorithm",
        "paragraph",
    ] {
        suggester.insert(w);
    }
    let ranked = suggester.suggest("qord", 1, 3);
    assert_eq!(ranked.first().map(|r| r.candidate.as_str()), Some("word"));

    let phon_ranked = suggester.suggest("filosophy", 2, 3);
    assert!(phon_ranked
        .iter()
        .any(|r| r.candidate == "philosophy" && r.phonetic_match));
}

#[test]
fn proof_engine_suggest_ranked_uses_embedded_dictionary() {
    let mut engine = ProofEngine::new();
    let ranked = engine.suggest_ranked("documnt", "en-US", 2);
    assert!(ranked.iter().any(|r| r.candidate == "document"));
}

#[test]
fn compact_hyphen_trie_radix_splits_and_exports_patterns_faithfully() {
    let mut trie = CompactHyphenTrie::new(HyphenTrieConfig::default());
    let pats = [".al3t", ".al5go", ".an1c", ".an3te", "2b1b", "3tion"];
    assert_eq!(
        trie.merge_patterns(&pats, PatternMergePolicy::MaxWeight),
        pats.len()
    );

    let exported = trie.export_patterns();
    for pat in pats {
        assert!(
            exported.contains(&pat.to_string()),
            "missing pattern {}",
            pat
        );
    }
    let stats = trie.stats();
    assert_eq!(stats.pattern_count, pats.len());
    assert!(stats.node_count > 1);
    assert!(stats.total_edge_chars >= 14);
}

#[test]
fn compact_hyphen_trie_respects_left_right_min_and_exceptions() {
    let mut trie = CompactHyphenTrie::english_us();
    assert_eq!(trie.insert_delimiter("associate", "-"), "as-so-ciate");
    assert_eq!(trie.insert_delimiter("project", "-"), "pro-ject");
    assert_eq!(trie.insert_delimiter("hyphenation", "-"), "hy-phen-a-tion");

    trie.set_thresholds(4, 4);
    assert_eq!(trie.insert_delimiter("project", "-"), "project");
    assert_eq!(trie.insert_delimiter("hyphenation", "-"), "hyphen-a-tion");

    assert!(trie.remove_exception("project"));
    assert_eq!(
        trie.parse_exceptions("pro-ject, man-u-script; cus-tom-er"),
        3
    );
    trie.set_thresholds(2, 2);
    assert_eq!(trie.insert_delimiter("customer", "-"), "cus-tom-er");
}

#[test]
fn compact_hyphen_trie_priority_merge_policies_and_tex_parser() {
    let mut base = CompactHyphenTrie::new(HyphenTrieConfig {
        left_hyphen_min: 1,
        right_hyphen_min: 1,
        min_word_len: 3,
    });
    let tex = "\
% TeX hyphenation sample
\\patterns{
  a1b
  b2c
}
\\hyphenation{
  ex-am-ple
}
";
    let (pats, excs) = base.parse_tex_source(tex, PatternMergePolicy::MaxWeight);
    assert_eq!((pats, excs), (2, 1));
    assert_eq!(base.insert_delimiter("example", "-"), "ex-am-ple");

    let mut overlay = CompactHyphenTrie::new(base.config());
    overlay.insert_pattern("a4b", PatternMergePolicy::MaxWeight);

    let mut keep_copy = base.clone();
    keep_copy.merge_trie(&overlay, PatternMergePolicy::KeepExisting);
    assert_eq!(keep_copy.insert_delimiter("abcd", "-"), "a-bcd");

    let mut override_copy = base.clone();
    override_copy.merge_trie(&overlay, PatternMergePolicy::OverrideExisting);
    assert_eq!(override_copy.insert_delimiter("abcd", "-"), "abcd");
}

#[test]
fn compact_hyphen_trie_soft_hyphen_compound_and_paragraph_formatting() {
    let trie = CompactHyphenTrie::english_us();
    let soft = trie.insert_soft_hyphens("document");
    assert_eq!(soft, format!("doc{}u{}ment", SOFT_HYPHEN, SOFT_HYPHEN));
    assert_eq!(ProofEngine::new().hyphenate_soft("document"), soft);

    let compound = trie.insert_delimiter("document-paragraph", "|");
    assert_eq!(compound, "doc|u|ment-par|a|graph");

    let para = trie.hyphenate_text("The document algorithm!", "-");
    assert_eq!(para, "The doc-u-ment al-go-rithm!");
}
