// SPDX-License-Identifier: MIT OR Apache-2.0
//! Document analytics, readability indices, script profiling, n-gram frequency analysis,
//! outline tree construction, and structural link/bookmark integrity auditing.

use crate::compare_combine::paragraph_plain_text;
use docx4_model::{Block, InlineNode, Paragraph, RunItem, Table, WordDocument};
use std::collections::{BTreeMap, BTreeSet};

/// Script composition breakdown across Unicode character ranges.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptProfile {
    pub latin_chars: usize,
    pub hangul_chars: usize,
    pub han_chars: usize,
    pub kana_chars: usize,
    pub cyrillic_chars: usize,
    pub arabic_hebrew_chars: usize,
    pub digits: usize,
    pub punctuation: usize,
    pub whitespace: usize,
    pub other_chars: usize,
}

impl ScriptProfile {
    /// Returns the total number of non-whitespace characters classified.
    pub fn non_whitespace_total(&self) -> usize {
        self.latin_chars
            + self.hangul_chars
            + self.han_chars
            + self.kana_chars
            + self.cyrillic_chars
            + self.arabic_hebrew_chars
            + self.digits
            + self.punctuation
            + self.other_chars
    }

    /// Returns the dominant writing script name for this document.
    pub fn dominant_script(&self) -> &'static str {
        let candidates = [
            ("Latin", self.latin_chars),
            ("Hangul", self.hangul_chars),
            ("Han", self.han_chars),
            ("Kana", self.kana_chars),
            ("Cyrillic", self.cyrillic_chars),
            ("RTL", self.arabic_hebrew_chars),
        ];
        candidates
            .into_iter()
            .max_by_key(|&(_, count)| count)
            .filter(|&(_, count)| count > 0)
            .map(|(name, _)| name)
            .unwrap_or("Neutral")
    }
}

/// Multi-metric readability scores derived from sentence, word, character, and syllable counts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReadabilityReport {
    pub sentences: usize,
    pub words: usize,
    pub syllables: usize,
    pub complex_words: usize,
    pub letters_and_digits: usize,
    pub flesch_reading_ease: f64,
    pub flesch_kincaid_grade: f64,
    pub gunning_fog_index: f64,
    pub smog_index: f64,
    pub coleman_liau_index: f64,
    pub automated_readability_index: f64,
    pub estimated_reading_minutes: f64,
}

/// A node in the document's hierarchical heading outline tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineNode {
    pub block_index: usize,
    pub level: u8,
    pub text: String,
    pub style_id: Option<String>,
    pub children: Vec<OutlineNode>,
}

/// Link and bookmark cross-reference integrity findings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReferenceIntegrityReport {
    pub defined_bookmarks: BTreeSet<String>,
    pub referenced_anchors: Vec<(usize, String)>,
    pub broken_anchors: Vec<(usize, String)>,
    pub duplicate_bookmarks: Vec<String>,
    pub external_urls: Vec<(usize, String)>,
    pub empty_hyperlinks: Vec<usize>,
}

/// Complete analytics snapshot over a `WordDocument`.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentAnalyticsReport {
    pub paragraph_count: usize,
    pub empty_paragraph_count: usize,
    pub table_count: usize,
    pub table_cell_count: usize,
    pub run_count: usize,
    pub revision_insert_count: usize,
    pub revision_delete_count: usize,
    pub comment_marker_count: usize,
    pub footnote_ref_count: usize,
    pub endnote_ref_count: usize,
    pub script_profile: ScriptProfile,
    pub readability: ReadabilityReport,
    pub style_usage: BTreeMap<String, usize>,
    pub font_inventory: BTreeMap<String, usize>,
    pub top_keywords: Vec<(String, usize)>,
    pub top_bigrams: Vec<(String, usize)>,
    pub outline_roots: Vec<OutlineNode>,
    pub reference_integrity: ReferenceIntegrityReport,
}

/// Runs a full single-pass structural, linguistic, and typographic audit over `doc`.
pub fn analyze_document(doc: &WordDocument) -> DocumentAnalyticsReport {
    let mut full_text = String::new();
    let mut stats = StructuralCounters::default();
    let mut style_usage = BTreeMap::new();
    let mut font_inventory = BTreeMap::new();
    let mut flat_headings = Vec::new();

    for (idx, blk) in doc.body.blocks.iter().enumerate() {
        match blk {
            Block::Paragraph(p) => {
                stats.paragraph_count += 1;
                inspect_paragraph(
                    idx,
                    p,
                    &mut full_text,
                    &mut stats,
                    &mut style_usage,
                    &mut font_inventory,
                    &mut flat_headings,
                );
            }
            Block::Table(t) => {
                stats.table_count += 1;
                inspect_table(
                    t,
                    &mut full_text,
                    &mut stats,
                    &mut style_usage,
                    &mut font_inventory,
                );
            }
            Block::Sdt(_) => {}
            Block::Opaque(_) => {}
        }
    }

    let script_profile = profile_scripts(&full_text);
    let readability = compute_readability_report(&full_text);
    let top_keywords = extract_top_keywords(&full_text, 15);
    let top_bigrams = extract_top_bigrams(&full_text, 10);
    let outline_roots = build_outline_tree(&flat_headings);
    let reference_integrity = audit_reference_integrity(doc);

    DocumentAnalyticsReport {
        paragraph_count: stats.paragraph_count,
        empty_paragraph_count: stats.empty_paragraph_count,
        table_count: stats.table_count,
        table_cell_count: stats.table_cell_count,
        run_count: stats.run_count,
        revision_insert_count: stats.revision_insert_count,
        revision_delete_count: stats.revision_delete_count,
        comment_marker_count: stats.comment_marker_count,
        footnote_ref_count: stats.footnote_ref_count,
        endnote_ref_count: stats.endnote_ref_count,
        script_profile,
        readability,
        style_usage,
        font_inventory,
        top_keywords,
        top_bigrams,
        outline_roots,
        reference_integrity,
    }
}

#[derive(Default)]
struct StructuralCounters {
    paragraph_count: usize,
    empty_paragraph_count: usize,
    table_count: usize,
    table_cell_count: usize,
    run_count: usize,
    revision_insert_count: usize,
    revision_delete_count: usize,
    comment_marker_count: usize,
    footnote_ref_count: usize,
    endnote_ref_count: usize,
}

fn inspect_paragraph(
    idx: usize,
    p: &Paragraph,
    full_text: &mut String,
    stats: &mut StructuralCounters,
    style_usage: &mut BTreeMap<String, usize>,
    font_inventory: &mut BTreeMap<String, usize>,
    flat_headings: &mut Vec<(usize, u8, String, Option<String>)>,
) {
    let text = paragraph_plain_text(p);
    if text.trim().is_empty() {
        stats.empty_paragraph_count += 1;
    } else {
        if !full_text.is_empty() {
            full_text.push('\n');
        }
        full_text.push_str(&text);
    }

    let style_name = p.props.style_id.as_deref().unwrap_or("Normal").to_string();
    *style_usage.entry(style_name).or_insert(0) += 1;

    if let Some(level) = detect_heading_level(p) {
        flat_headings.push((
            idx,
            level,
            text.trim().to_string(),
            p.props.style_id.clone(),
        ));
    }

    for node in &p.inlines {
        count_inline_node(node, stats, font_inventory);
    }
}

fn inspect_table(
    t: &Table,
    full_text: &mut String,
    stats: &mut StructuralCounters,
    style_usage: &mut BTreeMap<String, usize>,
    font_inventory: &mut BTreeMap<String, usize>,
) {
    let mut ignored_headings = Vec::new();
    for row in &t.rows {
        for cell in &row.cells {
            stats.table_cell_count += 1;
            for blk in &cell.blocks {
                if let Block::Paragraph(p) = blk {
                    stats.paragraph_count += 1;
                    inspect_paragraph(
                        0,
                        p,
                        full_text,
                        stats,
                        style_usage,
                        font_inventory,
                        &mut ignored_headings,
                    );
                }
            }
        }
    }
}

fn count_inline_node(
    node: &InlineNode,
    stats: &mut StructuralCounters,
    font_inventory: &mut BTreeMap<String, usize>,
) {
    match node {
        InlineNode::Run(r) => count_run(r, stats, font_inventory),
        InlineNode::Inserted { runs, .. } => {
            stats.revision_insert_count += 1;
            for r in runs {
                count_run(r, stats, font_inventory);
            }
        }
        InlineNode::Deleted { runs, .. } => {
            stats.revision_delete_count += 1;
            for r in runs {
                count_run(r, stats, font_inventory);
            }
        }
        InlineNode::MovedFrom { runs, .. } | InlineNode::MovedTo { runs, .. } => {
            for r in runs {
                count_run(r, stats, font_inventory);
            }
        }
        InlineNode::CommentRangeStart { .. } => stats.comment_marker_count += 1,
        _ => {}
    }
}

fn count_run(
    r: &docx4_model::Run,
    stats: &mut StructuralCounters,
    font_inventory: &mut BTreeMap<String, usize>,
) {
    stats.run_count += 1;
    if let Some(fonts) = &r.props.fonts {
        for fam in [
            fonts.ascii.as_deref(),
            fonts.h_ansi.as_deref(),
            fonts.east_asia.as_deref(),
            fonts.cs.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            *font_inventory.entry(fam.to_string()).or_insert(0) += 1;
        }
    }
    for item in &r.items {
        match item {
            RunItem::FootnoteReference { .. } => stats.footnote_ref_count += 1,
            RunItem::EndnoteReference { .. } => stats.endnote_ref_count += 1,
            RunItem::CommentReference { .. } => stats.comment_marker_count += 1,
            _ => {}
        }
    }
}

/// Detects the 1-based heading level (`1..=9`) of a paragraph from `outline_lvl` or `HeadingN` style.
pub fn detect_heading_level(p: &Paragraph) -> Option<u8> {
    if let Some(lvl) = p.props.outline_lvl {
        if lvl < 9 {
            return Some(lvl + 1);
        }
    }
    if let Some(sid) = p.props.style_id.as_deref() {
        if let Some(rest) = sid
            .strip_prefix("Heading")
            .or_else(|| sid.strip_prefix("heading "))
        {
            if let Ok(n) = rest.trim().parse::<u8>() {
                if (1..=9).contains(&n) {
                    return Some(n);
                }
            }
        }
    }
    None
}

/// Classifies every Unicode scalar value in `text` into script buckets.
pub fn profile_scripts(text: &str) -> ScriptProfile {
    let mut prof = ScriptProfile::default();
    for ch in text.chars() {
        let cp = ch as u32;
        if ch.is_whitespace() {
            prof.whitespace += 1;
        } else if ch.is_ascii_digit() {
            prof.digits += 1;
        } else if ch.is_ascii_punctuation()
            || (0x2000..=0x206F).contains(&cp)
            || (0x3000..=0x303F).contains(&cp)
        {
            prof.punctuation += 1;
        } else if (0xAC00..=0xD7A3).contains(&cp)
            || (0x1100..=0x11FF).contains(&cp)
            || (0x3130..=0x318F).contains(&cp)
        {
            prof.hangul_chars += 1;
        } else if (0x4E00..=0x9FFF).contains(&cp) || (0x3400..=0x4DBF).contains(&cp) {
            prof.han_chars += 1;
        } else if (0x3040..=0x30FF).contains(&cp) {
            prof.kana_chars += 1;
        } else if (0x0400..=0x04FF).contains(&cp) {
            prof.cyrillic_chars += 1;
        } else if (0x0590..=0x06FF).contains(&cp) {
            prof.arabic_hebrew_chars += 1;
        } else if ch.is_alphabetic() {
            prof.latin_chars += 1;
        } else {
            prof.other_chars += 1;
        }
    }
    prof
}

/// Computes six standard readability indices and estimated reading time for `text`.
pub fn compute_readability_report(text: &str) -> ReadabilityReport {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let words = tokens.len();
    if words == 0 {
        return ReadabilityReport::default();
    }
    let sentences = count_sentences(text).max(1);
    let mut syllables = 0usize;
    let mut complex_words = 0usize;
    let mut letters_and_digits = 0usize;
    for w in &tokens {
        let s = count_word_syllables(w);
        syllables += s;
        if s >= 3 {
            complex_words += 1;
        }
        letters_and_digits += w.chars().filter(|c| c.is_alphanumeric()).count();
    }
    let w_f = words as f64;
    let s_f = sentences as f64;
    let syl_f = syllables.max(1) as f64;
    let cmp_f = complex_words as f64;
    let l_f = letters_and_digits as f64;

    let flesch_reading_ease = 206.835 - 1.015 * (w_f / s_f) - 84.6 * (syl_f / w_f);
    let flesch_kincaid_grade = (0.39 * (w_f / s_f) + 11.8 * (syl_f / w_f) - 15.59).max(0.0);
    let gunning_fog_index = (0.4 * ((w_f / s_f) + 100.0 * (cmp_f / w_f))).max(0.0);
    let smog_index = (1.0430 * (cmp_f * (30.0 / s_f)).sqrt() + 3.1291).max(0.0);
    let l_per_100 = (l_f / w_f) * 100.0;
    let s_per_100 = (s_f / w_f) * 100.0;
    let coleman_liau_index = (0.0588 * l_per_100 - 0.296 * s_per_100 - 15.8).max(0.0);
    let automated_readability_index = (4.71 * (l_f / w_f) + 0.5 * (w_f / s_f) - 21.43).max(0.0);
    let estimated_reading_minutes = w_f / 225.0;

    ReadabilityReport {
        sentences,
        words,
        syllables,
        complex_words,
        letters_and_digits,
        flesch_reading_ease,
        flesch_kincaid_grade,
        gunning_fog_index,
        smog_index,
        coleman_liau_index,
        automated_readability_index,
        estimated_reading_minutes,
    }
}

fn count_sentences(text: &str) -> usize {
    let mut count = 0usize;
    let mut has_word = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            has_word = true;
        } else if matches!(
            ch,
            '.' | '!' | '?' | '\u{3002}' | '\u{FF01}' | '\u{FF1F}' | '\n'
        ) && has_word
        {
            count += 1;
            has_word = false;
        }
    }
    if has_word {
        count += 1;
    }
    count
}

/// Estimates syllable count for Latin and CJK/Hangul words.
pub fn count_word_syllables(word: &str) -> usize {
    let mut cjk_syllables = 0usize;
    let mut latin_buf = String::new();
    for ch in word.chars() {
        let cp = ch as u32;
        if (0xAC00..=0xD7A3).contains(&cp)
            || (0x4E00..=0x9FFF).contains(&cp)
            || (0x3040..=0x30FF).contains(&cp)
        {
            cjk_syllables += 1;
        } else if ch.is_ascii_alphabetic() {
            latin_buf.push(ch.to_ascii_lowercase());
        }
    }
    if latin_buf.is_empty() {
        return cjk_syllables.max(1);
    }
    let mut groups = 0usize;
    let mut prev_vowel = false;
    for b in latin_buf.bytes() {
        let is_v = matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y');
        if is_v && !prev_vowel {
            groups += 1;
        }
        prev_vowel = is_v;
    }
    if latin_buf.ends_with('e') && !latin_buf.ends_with("le") && groups > 1 {
        groups -= 1;
    }
    (cjk_syllables + groups.max(1)).max(1)
}

/// Extracts top `limit` stop-word-filtered keywords ranked by frequency.
pub fn extract_top_keywords(text: &str, limit: usize) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for tok in normalize_word_tokens(text) {
        if tok.chars().count() < 2 || is_common_stopword(&tok) {
            continue;
        }
        *counts.entry(tok).or_insert(0) += 1;
    }
    rank_frequency_map(counts, limit)
}

/// Extracts top `limit` adjacent word bigrams ranked by frequency.
pub fn extract_top_bigrams(text: &str, limit: usize) -> Vec<(String, usize)> {
    let tokens = normalize_word_tokens(text);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for pair in tokens.windows(2) {
        if is_common_stopword(&pair[0]) || is_common_stopword(&pair[1]) {
            continue;
        }
        let key = format!("{} {}", pair[0], pair[1]);
        *counts.entry(key).or_insert(0) += 1;
    }
    rank_frequency_map(counts, limit)
}

fn normalize_word_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            for low in ch.to_lowercase() {
                cur.push(low);
            }
        } else if !cur.is_empty() {
            tokens.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn is_common_stopword(w: &str) -> bool {
    matches!(
        w,
        "the"
            | "and"
            | "for"
            | "with"
            | "that"
            | "this"
            | "from"
            | "are"
            | "was"
            | "were"
            | "have"
            | "has"
            | "into"
            | "not"
            | "but"
            | "you"
            | "our"
            | "its"
            | "can"
            | "will"
    )
}

fn rank_frequency_map(counts: BTreeMap<String, usize>, limit: usize) -> Vec<(String, usize)> {
    let mut pairs: Vec<(String, usize)> = counts.into_iter().collect();
    pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    pairs.truncate(limit);
    pairs
}

/// Converts a flat sequence of `(block_index, level, text, style_id)` headings into a nested tree.
pub fn build_outline_tree(flat: &[(usize, u8, String, Option<String>)]) -> Vec<OutlineNode> {
    let mut roots: Vec<OutlineNode> = Vec::new();
    for (block_index, level, text, style_id) in flat {
        let node = OutlineNode {
            block_index: *block_index,
            level: *level,
            text: text.clone(),
            style_id: style_id.clone(),
            children: Vec::new(),
        };
        insert_outline_node(&mut roots, node);
    }
    roots
}

fn insert_outline_node(siblings: &mut Vec<OutlineNode>, node: OutlineNode) {
    if let Some(last) = siblings.last_mut() {
        if node.level > last.level {
            insert_outline_node(&mut last.children, node);
            return;
        }
    }
    siblings.push(node);
}

/// Audits bookmark definitions, duplicate bookmarks, internal anchor targets, and external hyperlinks.
pub fn audit_reference_integrity(doc: &WordDocument) -> ReferenceIntegrityReport {
    let mut rep = ReferenceIntegrityReport::default();
    for (bi, blk) in doc.body.blocks.iter().enumerate() {
        if let Block::Paragraph(p) = blk {
            for node in &p.inlines {
                match node {
                    InlineNode::BookmarkStart { name, .. } => {
                        if !rep.defined_bookmarks.insert(name.clone()) {
                            rep.duplicate_bookmarks.push(name.clone());
                        }
                    }
                    InlineNode::Opaque(el) if el.qname == "w:hyperlink" => {
                        let txt = el.text_concat();
                        if txt.trim().is_empty() {
                            rep.empty_hyperlinks.push(bi);
                        }
                        if let Some(anc) = el.attr("w:anchor") {
                            rep.referenced_anchors.push((bi, anc.to_string()));
                        }
                        if let Some(url) = el.attr("w:tooltip") {
                            rep.external_urls.push((bi, url.to_string()));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    for (bi, anc) in &rep.referenced_anchors {
        if !rep.defined_bookmarks.contains(anc) {
            rep.broken_anchors.push((*bi, anc.clone()));
        }
    }
    rep
}
