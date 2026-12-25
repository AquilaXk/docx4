// SPDX-License-Identifier: MIT OR Apache-2.0
//! Arabic, Syriac, and N'Ko contextual joining state machines, mandatory and optional ligatures,
//! canonical Shadda/vowel mark reordering, and calligraphic Kashida (`Tatweel`) insertion analysis.

use crate::arabic_data::{
    arabic_joining_type, lam_alef_ligature, lookup_arabic_forms, ArabicJoiningType,
};

/// Semitic and cursive RTL scripts handled by this module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SemiticScript {
    Arabic,
    Syriac,
    NKo,
    Other,
}

/// Complete Unicode `Joining_Type` classification including `LeftJoining` for Syriac/N'Ko.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SemiticJoiningType {
    NonJoining,
    RightJoining,
    LeftJoining,
    DualJoining,
    JoinCausing,
    Transparent,
}

/// Contextual positional form including Syriac `Alaph` contextual final variants (`Fin2`/`Fin3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SemiticPositionalForm {
    Isolated,
    Initial,
    Medial,
    Final,
    SyriacFinal2,
    SyriacFinal3,
}

impl SemiticPositionalForm {
    /// Returns the OpenType GSUB feature tag associated with this contextual form.
    pub fn opentype_tag(self) -> [u8; 4] {
        match self {
            Self::Isolated => *b"isol",
            Self::Initial => *b"init",
            Self::Medial => *b"medi",
            Self::Final => *b"fina",
            Self::SyriacFinal2 => *b"fin2",
            Self::SyriacFinal3 => *b"fin3",
        }
    }
}

/// Ligature kind identified during Semitic shaping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SemiticLigatureKind {
    None,
    LamAlefMandatory,
    AllahLigature,
    BehRehOptional,
    YehAlefMaksuraOptional,
}

/// Configuration flags for optional Arabic ligatures and canonical mark ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SemiticShapingConfig {
    pub enable_optional_ligatures: bool,
    pub enable_allah_ligature: bool,
    pub canonical_mark_reorder: bool,
}

impl Default for SemiticShapingConfig {
    fn default() -> Self {
        Self {
            enable_optional_ligatures: false,
            enable_allah_ligature: true,
            canonical_mark_reorder: true,
        }
    }
}

/// Single shaped cluster produced by the Semitic contextual shaper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapedSemiticCluster {
    pub logical_start: usize,
    pub logical_len: usize,
    pub script: SemiticScript,
    pub original_char: char,
    pub shaped_char: char,
    pub joining_type: SemiticJoiningType,
    pub form: SemiticPositionalForm,
    pub ligature: SemiticLigatureKind,
    pub attached_marks: Vec<char>,
}

/// Calligraphic priority tier for Kashida (`U+0640`) elongation placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KashidaPriority {
    ExplicitTatweel = 1,
    AfterSeenSadTahKaf = 2,
    BeforeFinalHahDalRehWaw = 3,
    BeforeFinalKafYeh = 4,
    AfterBehTehNoonYeh = 5,
    GeneralDualJoining = 6,
}

/// Single valid Kashida insertion point within a shaped word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KashidaOpportunity {
    pub cluster_index: usize,
    pub logical_char_index: usize,
    pub anchor_char: char,
    pub priority: KashidaPriority,
    pub word_index: usize,
}

/// Classifies a character into [`SemiticScript`].
pub fn detect_semitic_script(ch: char) -> SemiticScript {
    let cp = ch as u32;
    if matches!(cp, 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
    {
        SemiticScript::Arabic
    } else if matches!(cp, 0x0700..=0x074F | 0x0860..=0x086F) {
        SemiticScript::Syriac
    } else if (0x07C0..=0x07FF).contains(&cp) {
        SemiticScript::NKo
    } else {
        SemiticScript::Other
    }
}

/// Returns the Unicode `Joining_Type` for Arabic, Syriac, and N'Ko codepoints.
pub fn semitic_joining_type(ch: char) -> SemiticJoiningType {
    let cp = ch as u32;
    if matches!(cp, 0x200D | 0x0640 | 0x07FA) {
        return SemiticJoiningType::JoinCausing;
    }
    if cp == 0x200C {
        return SemiticJoiningType::NonJoining;
    }
    match detect_semitic_script(ch) {
        SemiticScript::Arabic => classify_arabic_joining(ch),
        SemiticScript::Syriac => classify_syriac_joining(cp),
        SemiticScript::NKo => classify_nko_joining(cp),
        SemiticScript::Other => SemiticJoiningType::NonJoining,
    }
}

fn classify_arabic_joining(ch: char) -> SemiticJoiningType {
    let cp = ch as u32;
    if matches!(
        cp,
        0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4
            | 0x06E7..=0x06E8 | 0x06EA..=0x06ED | 0x08D3..=0x08E1 | 0x08E3..=0x08FF
    ) {
        return SemiticJoiningType::Transparent;
    }
    if matches!(cp, 0x08A0..=0x08B4 | 0x08B6..=0x08BD) {
        return SemiticJoiningType::DualJoining;
    }
    match arabic_joining_type(ch) {
        ArabicJoiningType::NonJoining => SemiticJoiningType::NonJoining,
        ArabicJoiningType::RightJoining => SemiticJoiningType::RightJoining,
        ArabicJoiningType::DualJoining => SemiticJoiningType::DualJoining,
        ArabicJoiningType::JoinCausing => SemiticJoiningType::JoinCausing,
        ArabicJoiningType::Transparent => SemiticJoiningType::Transparent,
    }
}

fn classify_syriac_joining(cp: u32) -> SemiticJoiningType {
    if matches!(cp, 0x0711 | 0x0730..=0x074A) {
        return SemiticJoiningType::Transparent;
    }
    if matches!(
        cp,
        0x0710 | 0x0715..=0x0719 | 0x071E | 0x0728 | 0x072A | 0x072C | 0x072F | 0x074D
    ) {
        return SemiticJoiningType::RightJoining;
    }
    if matches!(cp, 0x0712..=0x0714 | 0x071A..=0x071D | 0x071F..=0x0727 | 0x0729 | 0x072B | 0x072D..=0x072E | 0x074E..=0x074F | 0x0860..=0x086A)
    {
        return SemiticJoiningType::DualJoining;
    }
    SemiticJoiningType::NonJoining
}

fn classify_nko_joining(cp: u32) -> SemiticJoiningType {
    if matches!(cp, 0x07EB..=0x07F3 | 0x07FD) {
        return SemiticJoiningType::Transparent;
    }
    if (0x07CA..=0x07EA).contains(&cp) {
        return SemiticJoiningType::DualJoining;
    }
    if cp == 0x07FA {
        return SemiticJoiningType::JoinCausing;
    }
    SemiticJoiningType::NonJoining
}

fn joins_to_following(jt: SemiticJoiningType) -> bool {
    matches!(
        jt,
        SemiticJoiningType::DualJoining
            | SemiticJoiningType::LeftJoining
            | SemiticJoiningType::JoinCausing
    )
}

fn joins_to_preceding(jt: SemiticJoiningType) -> bool {
    matches!(
        jt,
        SemiticJoiningType::DualJoining
            | SemiticJoiningType::RightJoining
            | SemiticJoiningType::JoinCausing
    )
}

/// Returns Unicode Canonical Combining Class subset relevant to Arabic/Syriac/N'Ko marks.
pub(crate) fn semitic_combining_class(ch: char) -> u8 {
    match ch as u32 {
        0x064B..=0x0652 => (ch as u32 - 0x064B + 27) as u8,
        0x0670 => 35,
        0x0653..=0x065F | 0x07EB..=0x07F3 => 230,
        0x0730..=0x074A => 220,
        _ => 0,
    }
}

/// Canonically orders combining marks on an Arabic base character (placing Shadda cleanly with vowels).
pub fn reorder_semitic_marks(marks: &mut [char]) {
    if marks.len() >= 2 {
        marks.sort_by_key(|&m| mark_sort_weight(m));
    }
}

fn mark_sort_weight(ch: char) -> (u8, u32) {
    let cp = ch as u32;
    let tier = match cp {
        0x0651 => 10,
        0x064B..=0x0650 | 0x0652 | 0x0670 => 20,
        0x0653..=0x065F => 30,
        _ => semitic_combining_class(ch).max(40),
    };
    (tier, cp)
}

struct PendingCluster {
    logical_start: usize,
    logical_len: usize,
    script: SemiticScript,
    original_char: char,
    ligature_char: Option<char>,
    ligature_kind: SemiticLigatureKind,
    joining_override: Option<SemiticJoiningType>,
    marks: Vec<char>,
}

/// Shapes a logical run of Arabic, Syriac, or N'Ko text into contextual clusters.
pub fn shape_semitic_run(text: &str, config: SemiticShapingConfig) -> Vec<ShapedSemiticCluster> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let clusters = build_pending_clusters(&chars, config);
    resolve_contextual_forms(&clusters)
}

fn build_pending_clusters(chars: &[char], config: SemiticShapingConfig) -> Vec<PendingCluster> {
    let mut clusters: Vec<PendingCluster> = Vec::with_capacity(chars.len());
    let mut i = 0usize;
    while i < chars.len() {
        if let Some((cluster, consumed)) = try_consume_ligature(chars, i, &clusters, config) {
            clusters.push(cluster);
            i += consumed;
            continue;
        }
        let (cluster, consumed) = consume_plain_cluster(chars, i, config);
        clusters.push(cluster);
        i += consumed;
    }
    clusters
}

fn try_consume_ligature(
    chars: &[char],
    idx: usize,
    prev_clusters: &[PendingCluster],
    config: SemiticShapingConfig,
) -> Option<(PendingCluster, usize)> {
    if config.enable_allah_ligature {
        if let Some((consumed, marks)) = try_match_allah_ligature(chars, idx) {
            return Some((
                make_lig_cluster(
                    idx,
                    consumed,
                    chars[idx],
                    Some('\u{FDF2}'),
                    SemiticLigatureKind::AllahLigature,
                    SemiticJoiningType::NonJoining,
                    marks,
                    config,
                ),
                consumed,
            ));
        }
    }
    if let Some((consumed, alef_cp, marks)) = try_match_lam_alef(chars, idx) {
        let lig = lam_alef_ligature(alef_cp, prev_cluster_joins_following(prev_clusters));
        return Some((
            make_lig_cluster(
                idx,
                consumed,
                chars[idx],
                lig,
                SemiticLigatureKind::LamAlefMandatory,
                SemiticJoiningType::RightJoining,
                marks,
                config,
            ),
            consumed,
        ));
    }
    if config.enable_optional_ligatures {
        if let Some((consumed, lig_ch, kind, marks)) = try_match_optional_ligature(chars, idx) {
            return Some((
                make_lig_cluster(
                    idx,
                    consumed,
                    chars[idx],
                    Some(lig_ch),
                    kind,
                    SemiticJoiningType::RightJoining,
                    marks,
                    config,
                ),
                consumed,
            ));
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn make_lig_cluster(
    logical_start: usize,
    logical_len: usize,
    original_char: char,
    ligature_char: Option<char>,
    ligature_kind: SemiticLigatureKind,
    joining: SemiticJoiningType,
    mut marks: Vec<char>,
    config: SemiticShapingConfig,
) -> PendingCluster {
    if config.canonical_mark_reorder {
        reorder_semitic_marks(&mut marks);
    }
    PendingCluster {
        logical_start,
        logical_len,
        script: SemiticScript::Arabic,
        original_char,
        ligature_char,
        ligature_kind,
        joining_override: Some(joining),
        marks,
    }
}

fn consume_plain_cluster(
    chars: &[char],
    idx: usize,
    config: SemiticShapingConfig,
) -> (PendingCluster, usize) {
    let ch = chars[idx];
    let mut marks = Vec::new();
    let mut j = idx + 1;
    while j < chars.len() && semitic_joining_type(chars[j]) == SemiticJoiningType::Transparent {
        marks.push(chars[j]);
        j += 1;
    }
    if config.canonical_mark_reorder {
        reorder_semitic_marks(&mut marks);
    }
    let cluster = PendingCluster {
        logical_start: idx,
        logical_len: j - idx,
        script: detect_semitic_script(ch),
        original_char: ch,
        ligature_char: None,
        ligature_kind: SemiticLigatureKind::None,
        joining_override: None,
        marks,
    };
    (cluster, j - idx)
}

fn prev_cluster_joins_following(clusters: &[PendingCluster]) -> bool {
    for c in clusters.iter().rev() {
        let jt = c
            .joining_override
            .unwrap_or_else(|| semitic_joining_type(c.original_char));
        if jt != SemiticJoiningType::Transparent {
            return joins_to_following(jt);
        }
    }
    false
}

fn collect_transparent_marks(chars: &[char], mut pos: usize, marks: &mut Vec<char>) -> usize {
    while pos < chars.len() && semitic_joining_type(chars[pos]) == SemiticJoiningType::Transparent {
        marks.push(chars[pos]);
        pos += 1;
    }
    pos
}

fn try_match_lam_alef(chars: &[char], idx: usize) -> Option<(usize, u32, Vec<char>)> {
    if chars[idx] != '\u{0644}' {
        return None;
    }
    let mut marks = Vec::new();
    let j = collect_transparent_marks(chars, idx + 1, &mut marks);
    let alef_cp = *chars.get(j)? as u32;
    if !matches!(alef_cp, 0x0622 | 0x0623 | 0x0625 | 0x0627) {
        return None;
    }
    let end = collect_transparent_marks(chars, j + 1, &mut marks);
    Some((end - idx, alef_cp, marks))
}

fn try_match_allah_ligature(chars: &[char], idx: usize) -> Option<(usize, Vec<char>)> {
    if chars[idx] != '\u{0627}' {
        return None;
    }
    let mut marks = Vec::new();
    let mut pos = idx + 1;
    for expected in ['\u{0644}', '\u{0644}', '\u{0647}'] {
        pos = collect_transparent_marks(chars, pos, &mut marks);
        if chars.get(pos).copied() != Some(expected) {
            return None;
        }
        pos += 1;
    }
    pos = collect_transparent_marks(chars, pos, &mut marks);
    if chars
        .get(pos)
        .is_some_and(|&c| semitic_joining_type(c) != SemiticJoiningType::NonJoining)
    {
        return None;
    }
    Some((pos - idx, marks))
}

fn try_match_optional_ligature(
    chars: &[char],
    idx: usize,
) -> Option<(usize, char, SemiticLigatureKind, Vec<char>)> {
    let mut marks = Vec::new();
    let j = collect_transparent_marks(chars, idx + 1, &mut marks);
    let second = *chars.get(j)?;
    let (lig_ch, kind) = match (chars[idx], second) {
        ('\u{0628}', '\u{0649}') => ('\u{FC08}', SemiticLigatureKind::YehAlefMaksuraOptional),
        ('\u{0628}', '\u{064A}') => ('\u{FC09}', SemiticLigatureKind::YehAlefMaksuraOptional),
        ('\u{062A}', '\u{0649}') => ('\u{FC0E}', SemiticLigatureKind::YehAlefMaksuraOptional),
        ('\u{062A}', '\u{064A}') => ('\u{FC0F}', SemiticLigatureKind::YehAlefMaksuraOptional),
        ('\u{0646}', '\u{0649}') => ('\u{FC4E}', SemiticLigatureKind::YehAlefMaksuraOptional),
        ('\u{0646}', '\u{064A}') => ('\u{FC4F}', SemiticLigatureKind::YehAlefMaksuraOptional),
        ('\u{0628}', '\u{0631}') => ('\u{0628}', SemiticLigatureKind::BehRehOptional),
        ('\u{062A}', '\u{0631}') => ('\u{062A}', SemiticLigatureKind::BehRehOptional),
        ('\u{064A}', '\u{0631}') => ('\u{064A}', SemiticLigatureKind::BehRehOptional),
        _ => return None,
    };
    let end = collect_transparent_marks(chars, j + 1, &mut marks);
    Some((end - idx, lig_ch, kind, marks))
}

fn resolve_contextual_forms(clusters: &[PendingCluster]) -> Vec<ShapedSemiticCluster> {
    let jtypes: Vec<SemiticJoiningType> = clusters
        .iter()
        .map(|c| {
            c.joining_override
                .unwrap_or_else(|| semitic_joining_type(c.original_char))
        })
        .collect();
    let mut out = Vec::with_capacity(clusters.len());
    for (idx, cluster) in clusters.iter().enumerate() {
        let jt = jtypes[idx];
        let prev_idx = (0..idx)
            .rev()
            .find(|&p| jtypes[p] != SemiticJoiningType::Transparent);
        let next_idx =
            ((idx + 1)..clusters.len()).find(|&p| jtypes[p] != SemiticJoiningType::Transparent);
        let joins_prev =
            prev_idx.is_some_and(|p| joins_to_following(jtypes[p])) && joins_to_preceding(jt);
        let joins_next =
            joins_to_following(jt) && next_idx.is_some_and(|n| joins_to_preceding(jtypes[n]));
        let form = resolve_positional_form(cluster, prev_idx, clusters, joins_prev, joins_next);
        out.push(ShapedSemiticCluster {
            logical_start: cluster.logical_start,
            logical_len: cluster.logical_len,
            script: cluster.script,
            original_char: cluster.original_char,
            shaped_char: resolve_shaped_char(cluster, form),
            joining_type: jt,
            form,
            ligature: cluster.ligature_kind,
            attached_marks: cluster.marks.clone(),
        });
    }
    out
}

fn resolve_positional_form(
    cluster: &PendingCluster,
    prev_idx: Option<usize>,
    clusters: &[PendingCluster],
    joins_prev: bool,
    joins_next: bool,
) -> SemiticPositionalForm {
    if cluster.script == SemiticScript::Syriac && cluster.original_char == '\u{0710}' && !joins_prev
    {
        if let Some(p) = prev_idx {
            let prev_ch = clusters[p].original_char;
            if matches!(prev_ch, '\u{0715}' | '\u{0716}' | '\u{072A}' | '\u{072F}') {
                return SemiticPositionalForm::SyriacFinal2;
            }
            if clusters[p].script == SemiticScript::Syriac
                && semitic_joining_type(prev_ch) == SemiticJoiningType::RightJoining
            {
                return SemiticPositionalForm::SyriacFinal3;
            }
        }
    }
    match (joins_prev, joins_next) {
        (false, false) => SemiticPositionalForm::Isolated,
        (false, true) => SemiticPositionalForm::Initial,
        (true, true) => SemiticPositionalForm::Medial,
        (true, false) => SemiticPositionalForm::Final,
    }
}

fn resolve_shaped_char(cluster: &PendingCluster, form: SemiticPositionalForm) -> char {
    if let Some(lig) = cluster.ligature_char {
        return lig;
    }
    if cluster.script == SemiticScript::Arabic {
        if let Some(entry) = lookup_arabic_forms(cluster.original_char) {
            let cp = match form {
                SemiticPositionalForm::Isolated => entry.isolated,
                SemiticPositionalForm::Initial => entry.initial,
                SemiticPositionalForm::Medial => entry.medial,
                SemiticPositionalForm::Final
                | SemiticPositionalForm::SyriacFinal2
                | SemiticPositionalForm::SyriacFinal3 => entry.final_form,
            };
            return char::from_u32(cp).unwrap_or(cluster.original_char);
        }
    }
    cluster.original_char
}

/// Analyzes a shaped Semitic sequence for calligraphic Kashida (`U+0640`) elongation slots.
pub fn analyze_kashida_opportunities(clusters: &[ShapedSemiticCluster]) -> Vec<KashidaOpportunity> {
    let mut opportunities = Vec::new();
    let mut word_index = 0usize;
    let mut in_word = false;
    for (idx, cluster) in clusters.iter().enumerate() {
        let is_arabic = cluster.script == SemiticScript::Arabic
            && cluster.joining_type != SemiticJoiningType::NonJoining;
        if !is_arabic {
            if in_word {
                word_index += 1;
                in_word = false;
            }
            continue;
        }
        in_word = true;
        if let Some(priority) = evaluate_kashida_slot(clusters, idx) {
            opportunities.push(KashidaOpportunity {
                cluster_index: idx,
                logical_char_index: cluster.logical_start,
                anchor_char: cluster.original_char,
                priority,
                word_index,
            });
        }
    }
    opportunities
}

fn evaluate_kashida_slot(clusters: &[ShapedSemiticCluster], idx: usize) -> Option<KashidaPriority> {
    let cur = &clusters[idx];
    if cur.ligature != SemiticLigatureKind::None {
        return None;
    }
    if cur.original_char == '\u{0640}' {
        return Some(KashidaPriority::ExplicitTatweel);
    }
    if !matches!(
        cur.form,
        SemiticPositionalForm::Initial | SemiticPositionalForm::Medial
    ) {
        return None;
    }
    let next = clusters.get(idx + 1)?;
    if next.script != SemiticScript::Arabic
        || next.joining_type == SemiticJoiningType::NonJoining
        || next.ligature == SemiticLigatureKind::LamAlefMandatory
    {
        return None;
    }
    classify_kashida_priority(cur, next)
}

fn classify_kashida_priority(
    cur: &ShapedSemiticCluster,
    next: &ShapedSemiticCluster,
) -> Option<KashidaPriority> {
    if matches!(
        cur.original_char,
        '\u{0633}'
            | '\u{0634}'
            | '\u{0635}'
            | '\u{0636}'
            | '\u{0637}'
            | '\u{0638}'
            | '\u{0643}'
            | '\u{06A9}'
            | '\u{06AF}'
    ) {
        return Some(KashidaPriority::AfterSeenSadTahKaf);
    }
    if next.form == SemiticPositionalForm::Final {
        if matches!(
            next.original_char,
            '\u{062C}'
                | '\u{062D}'
                | '\u{062E}'
                | '\u{062F}'
                | '\u{0630}'
                | '\u{0631}'
                | '\u{0632}'
                | '\u{0648}'
                | '\u{0627}'
                | '\u{0644}'
                | '\u{0629}'
                | '\u{0647}'
        ) {
            return Some(KashidaPriority::BeforeFinalHahDalRehWaw);
        }
        if matches!(
            next.original_char,
            '\u{0643}' | '\u{06A9}' | '\u{06AF}' | '\u{064A}' | '\u{0649}' | '\u{06CC}'
        ) {
            return Some(KashidaPriority::BeforeFinalKafYeh);
        }
    }
    if matches!(
        cur.original_char,
        '\u{0628}'
            | '\u{062A}'
            | '\u{062B}'
            | '\u{0646}'
            | '\u{064A}'
            | '\u{0641}'
            | '\u{0642}'
            | '\u{0645}'
    ) {
        return Some(KashidaPriority::AfterBehTehNoonYeh);
    }
    (cur.joining_type == SemiticJoiningType::DualJoining)
        .then_some(KashidaPriority::GeneralDualJoining)
}

/// Selects the highest-priority Kashida slot per word (preferring slots closer to word end on ties).
pub fn best_kashida_per_word(clusters: &[ShapedSemiticCluster]) -> Vec<KashidaOpportunity> {
    let mut best: Vec<KashidaOpportunity> = Vec::new();
    for opp in analyze_kashida_opportunities(clusters) {
        if let Some(prev) = best.last_mut().filter(|b| b.word_index == opp.word_index) {
            if opp.priority < prev.priority
                || (opp.priority == prev.priority && opp.cluster_index > prev.cluster_index)
            {
                *prev = opp;
            }
        } else {
            best.push(opp);
        }
    }
    best
}

/// Inserts `kashida_count` Tatweel (`U+0640`) elongation glyphs across words by priority order.
pub fn insert_kashidas_for_justification(
    text: &str,
    kashida_count: usize,
    config: SemiticShapingConfig,
) -> String {
    if kashida_count == 0 || text.is_empty() {
        return text.to_string();
    }
    let shaped = shape_semitic_run(text, config);
    let mut slots = best_kashida_per_word(&shaped);
    if slots.is_empty() {
        return text.to_string();
    }
    slots.sort_by_key(|s| (s.priority, std::cmp::Reverse(s.logical_char_index)));

    let chars: Vec<char> = text.chars().collect();
    let mut extra_after = vec![0usize; chars.len()];
    for step in 0..kashida_count {
        let target = slots[step % slots.len()].logical_char_index;
        if target < extra_after.len() {
            extra_after[target] += 1;
        }
    }
    let mut out = String::with_capacity(text.len() + kashida_count * 2);
    for (idx, &ch) in chars.iter().enumerate() {
        out.push(ch);
        for _ in 0..extra_after[idx] {
            out.push('\u{0640}');
        }
    }
    out
}
