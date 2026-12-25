// SPDX-License-Identifier: MIT OR Apache-2.0
//! Style inheritance graph cycle detector, topological sorter, validator, and minimal delta/rebase engine.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use docx4_model::{FontSlots, ParagraphBorders, ParagraphProps, RunProps};
use docx4_units::ToggleBitset16;

use crate::masks::{sync_legacy_toggles_mask, ParagraphPropsMask, RunPropsMask};
use crate::{StyleDef, StyleKind, StyleSheet};

/// Detected cycle in `w:basedOn` style inheritance links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleCycle {
    pub members: Vec<String>,
}

/// Structural integrity issue detected in a `StyleSheet`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StyleGraphIssue {
    InheritanceCycle(StyleCycle),
    MissingBasedOn {
        style_id: String,
        missing_parent: String,
    },
    KindMismatch {
        style_id: String,
        child_kind: Option<StyleKind>,
        parent_id: String,
        parent_kind: Option<StyleKind>,
    },
    MultipleDefaults {
        kind: StyleKind,
        style_ids: Vec<String>,
    },
}

/// Full structural validation report for a `StyleSheet`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StyleGraphReport {
    pub cycles: Vec<StyleCycle>,
    pub issues: Vec<StyleGraphIssue>,
    pub max_depth: usize,
    pub style_depths: BTreeMap<String, usize>,
}

impl StyleGraphReport {
    /// Returns `true` when the stylesheet contains no cycles or integrity errors.
    pub fn is_valid(&self) -> bool {
        self.cycles.is_empty() && self.issues.is_empty()
    }
}

/// Resolved `basedOn` inheritance chain with explicit cycle/missing-parent diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedStyleChain {
    pub ordered_ids: Vec<String>,
    pub cycle_detected_at: Option<String>,
    pub missing_parent: Option<String>,
}

/// Detects every cycle in `sheet.styles` using deterministic three-color DFS.
pub fn detect_style_cycles(sheet: &StyleSheet) -> Vec<StyleCycle> {
    let mut ids: Vec<&str> = sheet.styles.keys().map(String::as_str).collect();
    ids.sort_unstable();

    let mut color: HashMap<&str, u8> = HashMap::with_capacity(ids.len());
    let mut stack: Vec<&str> = Vec::new();
    let mut cycles: Vec<StyleCycle> = Vec::new();
    let mut seen_canonical: BTreeSet<Vec<String>> = BTreeSet::new();

    for start in ids {
        if color.get(start).copied().unwrap_or(0) != 0 {
            continue;
        }
        trace_cycle_from(
            start,
            sheet,
            &mut color,
            &mut stack,
            &mut cycles,
            &mut seen_canonical,
        );
    }
    cycles
}

fn trace_cycle_from<'a>(
    start: &'a str,
    sheet: &'a StyleSheet,
    color: &mut HashMap<&'a str, u8>,
    stack: &mut Vec<&'a str>,
    cycles: &mut Vec<StyleCycle>,
    seen: &mut BTreeSet<Vec<String>>,
) {
    stack.clear();
    let mut cur = Some(start);
    while let Some(id) = cur {
        match color.get(id).copied().unwrap_or(0) {
            1 => {
                if let Some(pos) = stack.iter().position(|&x| x == id) {
                    let members: Vec<String> =
                        stack[pos..].iter().map(|s| (*s).to_string()).collect();
                    let canonical = canonicalize_cycle(&members);
                    if seen.insert(canonical) {
                        cycles.push(StyleCycle { members });
                    }
                }
                break;
            }
            2 => break,
            _ => {
                color.insert(id, 1);
                stack.push(id);
                cur = sheet.styles.get(id).and_then(|sd| sd.based_on.as_deref());
            }
        }
    }
    for &node in stack.iter() {
        color.insert(node, 2);
    }
}

fn canonicalize_cycle(members: &[String]) -> Vec<String> {
    if members.is_empty() {
        return Vec::new();
    }
    let min_idx = members
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| a.cmp(b))
        .map(|(i, _)| i)
        .unwrap_or(0);
    let mut rotated = Vec::with_capacity(members.len());
    rotated.extend_from_slice(&members[min_idx..]);
    rotated.extend_from_slice(&members[..min_idx]);
    rotated
}

/// Traces a single style's ancestor chain from root parent down to `leaf_id` with cycle reporting.
pub fn resolve_style_chain_checked(sheet: &StyleSheet, leaf_id: &str) -> ResolvedStyleChain {
    let mut ordered_ids = Vec::new();
    let mut visited = HashSet::new();
    let mut cur = Some(leaf_id);
    let mut cycle_detected_at = None;
    let mut missing_parent = None;

    while let Some(id) = cur {
        if !visited.insert(id) {
            cycle_detected_at = Some(id.to_string());
            break;
        }
        if let Some(sd) = sheet.styles.get(id) {
            ordered_ids.push(sd.style_id.clone());
            cur = sd.based_on.as_deref();
        } else {
            missing_parent = Some(id.to_string());
            break;
        }
    }
    ordered_ids.reverse();
    ResolvedStyleChain {
        ordered_ids,
        cycle_detected_at,
        missing_parent,
    }
}

/// Validates a `StyleSheet` for cycles, dangling `basedOn` targets, kind mismatches, and duplicate defaults.
pub fn validate_style_graph(sheet: &StyleSheet) -> StyleGraphReport {
    let cycles = detect_style_cycles(sheet);
    let mut issues: Vec<StyleGraphIssue> = cycles
        .iter()
        .cloned()
        .map(StyleGraphIssue::InheritanceCycle)
        .collect();

    check_parent_references(sheet, &mut issues);
    check_duplicate_defaults(sheet, &mut issues);

    let mut style_depths = BTreeMap::new();
    let mut max_depth = 0usize;
    for id in sheet.styles.keys() {
        let chain = resolve_style_chain_checked(sheet, id);
        let depth = chain.ordered_ids.len().saturating_sub(1);
        max_depth = max_depth.max(depth);
        style_depths.insert(id.clone(), depth);
    }

    StyleGraphReport {
        cycles,
        issues,
        max_depth,
        style_depths,
    }
}

fn check_parent_references(sheet: &StyleSheet, issues: &mut Vec<StyleGraphIssue>) {
    let mut ids: Vec<&str> = sheet.styles.keys().map(String::as_str).collect();
    ids.sort_unstable();
    for id in ids {
        let Some(sd) = sheet.styles.get(id) else {
            continue;
        };
        let Some(parent_id) = sd.based_on.as_deref() else {
            continue;
        };
        match sheet.styles.get(parent_id) {
            None => issues.push(StyleGraphIssue::MissingBasedOn {
                style_id: sd.style_id.clone(),
                missing_parent: parent_id.to_string(),
            }),
            Some(parent) => {
                if sd.kind.is_some() && parent.kind.is_some() && sd.kind != parent.kind {
                    issues.push(StyleGraphIssue::KindMismatch {
                        style_id: sd.style_id.clone(),
                        child_kind: sd.kind,
                        parent_id: parent.style_id.clone(),
                        parent_kind: parent.kind,
                    });
                }
            }
        }
    }
}

fn check_duplicate_defaults(sheet: &StyleSheet, issues: &mut Vec<StyleGraphIssue>) {
    let mut by_kind: Vec<(StyleKind, Vec<String>)> = vec![
        (StyleKind::Paragraph, Vec::new()),
        (StyleKind::Character, Vec::new()),
        (StyleKind::Table, Vec::new()),
        (StyleKind::Numbering, Vec::new()),
    ];
    for sd in sheet.styles.values() {
        if !sd.is_default {
            continue;
        }
        if let Some(kind) = sd.kind {
            if let Some((_, list)) = by_kind.iter_mut().find(|(k, _)| *k == kind) {
                list.push(sd.style_id.clone());
            }
        }
    }
    for (kind, mut style_ids) in by_kind {
        if style_ids.len() > 1 {
            style_ids.sort();
            issues.push(StyleGraphIssue::MultipleDefaults { kind, style_ids });
        }
    }
}

/// Computes a deterministic parent-before-child topological ordering of acyclic styles.
/// Any styles locked in cycles are returned separately in the second tuple element.
pub fn topological_style_order(sheet: &StyleSheet) -> (Vec<String>, Vec<String>) {
    let (mut indegree, children) = build_style_adjacency(sheet);
    let mut queue: VecDeque<String> = indegree
        .iter()
        .filter_map(|(k, &deg)| if deg == 0 { Some(k.clone()) } else { None })
        .collect();
    let mut ordered = Vec::with_capacity(sheet.styles.len());

    while let Some(node) = queue.pop_front() {
        ordered.push(node.clone());
        if let Some(kids) = children.get(&node) {
            for kid in kids {
                if let Some(deg) = indegree.get_mut(kid) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        queue.push_back(kid.clone());
                    }
                }
            }
        }
    }

    let placed: HashSet<&str> = ordered.iter().map(String::as_str).collect();
    let cyclic = indegree
        .keys()
        .filter(|id| !placed.contains(id.as_str()))
        .cloned()
        .collect();
    (ordered, cyclic)
}

fn build_style_adjacency(
    sheet: &StyleSheet,
) -> (BTreeMap<String, usize>, BTreeMap<String, Vec<String>>) {
    let mut indegree: BTreeMap<String, usize> = BTreeMap::new();
    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, sd) in &sheet.styles {
        indegree.entry(id.clone()).or_insert(0);
        if let Some(parent) = &sd.based_on {
            if sheet.styles.contains_key(parent) {
                *indegree.entry(id.clone()).or_insert(0) += 1;
                children.entry(parent.clone()).or_default().push(id.clone());
            }
        }
    }
    for list in children.values_mut() {
        list.sort();
    }
    (indegree, children)
}

/// Returns all styles directly or transitively inheriting from `ancestor_id`.
pub fn descendants_of(sheet: &StyleSheet, ancestor_id: &str) -> Vec<String> {
    let mut kids: HashMap<&str, Vec<&str>> = HashMap::new();
    for (id, sd) in &sheet.styles {
        if let Some(parent) = sd.based_on.as_deref() {
            kids.entry(parent).or_default().push(id.as_str());
        }
    }
    let mut result = Vec::new();
    let mut visited = HashSet::new();
    visited.insert(ancestor_id);
    let mut queue = VecDeque::new();
    queue.push_back(ancestor_id);

    while let Some(cur) = queue.pop_front() {
        if let Some(children) = kids.get(cur) {
            for &kid in children {
                if visited.insert(kid) {
                    result.push(kid.to_string());
                    queue.push_back(kid);
                }
            }
        }
    }
    result.sort();
    result
}

/// Finds the lowest common ancestor style shared by `style_a` and `style_b`, if any.
pub fn lowest_common_ancestor(sheet: &StyleSheet, style_a: &str, style_b: &str) -> Option<String> {
    let chain_a = resolve_style_chain_checked(sheet, style_a).ordered_ids;
    let chain_b = resolve_style_chain_checked(sheet, style_b).ordered_ids;
    let mut lca = None;
    for (a, b) in chain_a.iter().zip(chain_b.iter()) {
        if a == b {
            lca = Some(a.clone());
        } else {
            break;
        }
    }
    lca
}

/// Minimal paragraph property delta needed to derive `target` from `parent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParagraphStyleDelta {
    pub changed_mask: ParagraphPropsMask,
    pub cleared_mask: ParagraphPropsMask,
    pub minimal_props: ParagraphProps,
}

/// Minimal run property delta needed to derive `target` from `parent`, preserving XOR toggle semantics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunStyleDelta {
    pub changed_mask: RunPropsMask,
    pub cleared_mask: RunPropsMask,
    pub toggle_xor_bits: u16,
    pub minimal_props: RunProps,
}

/// Combined paragraph and run minimal delta for a style definition relative to its parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleDiff {
    pub style_id: String,
    pub parent_id: Option<String>,
    pub paragraph: ParagraphStyleDelta,
    pub run: RunStyleDelta,
}

/// Computes the minimal `ParagraphProps` delta that turns `parent` into `target`.
pub fn diff_paragraph_props(
    parent: &ParagraphProps,
    target: &ParagraphProps,
) -> ParagraphStyleDelta {
    let mut out = ParagraphProps::default();
    let mut changed = ParagraphPropsMask::empty();
    let mut cleared = ParagraphPropsMask::empty();

    diff_para_flow(parent, target, &mut out, &mut changed, &mut cleared);
    diff_para_spacing_indent(parent, target, &mut out, &mut changed, &mut cleared);
    diff_para_borders_and_typo(parent, target, &mut out, &mut changed, &mut cleared);

    ParagraphStyleDelta {
        changed_mask: changed,
        cleared_mask: cleared,
        minimal_props: out,
    }
}

fn diff_opt<T: PartialEq + Clone>(
    p: &Option<T>,
    t: &Option<T>,
    bit: u64,
    dst: &mut Option<T>,
    changed: &mut ParagraphPropsMask,
    cleared: &mut ParagraphPropsMask,
) {
    if p != t {
        if t.is_some() {
            *dst = t.clone();
            changed.insert(bit);
        } else {
            cleared.insert(bit);
        }
    }
}

fn diff_para_flow(
    p: &ParagraphProps,
    t: &ParagraphProps,
    o: &mut ParagraphProps,
    ch: &mut ParagraphPropsMask,
    cl: &mut ParagraphPropsMask,
) {
    diff_opt(
        &p.keep_next,
        &t.keep_next,
        ParagraphPropsMask::KEEP_NEXT,
        &mut o.keep_next,
        ch,
        cl,
    );
    diff_opt(
        &p.keep_lines,
        &t.keep_lines,
        ParagraphPropsMask::KEEP_LINES,
        &mut o.keep_lines,
        ch,
        cl,
    );
    diff_opt(
        &p.page_break_before,
        &t.page_break_before,
        ParagraphPropsMask::PAGE_BREAK_BEFORE,
        &mut o.page_break_before,
        ch,
        cl,
    );
    diff_opt(
        &p.widow_control,
        &t.widow_control,
        ParagraphPropsMask::WIDOW_CONTROL,
        &mut o.widow_control,
        ch,
        cl,
    );
    diff_opt(
        &p.word_wrap,
        &t.word_wrap,
        ParagraphPropsMask::WORD_WRAP,
        &mut o.word_wrap,
        ch,
        cl,
    );
    diff_opt(
        &p.snap_to_grid,
        &t.snap_to_grid,
        ParagraphPropsMask::SNAP_TO_GRID,
        &mut o.snap_to_grid,
        ch,
        cl,
    );
    diff_opt(
        &p.contextual_spacing,
        &t.contextual_spacing,
        ParagraphPropsMask::CONTEXTUAL_SPACING,
        &mut o.contextual_spacing,
        ch,
        cl,
    );
    diff_opt(
        &p.num_id,
        &t.num_id,
        ParagraphPropsMask::NUM_ID,
        &mut o.num_id,
        ch,
        cl,
    );
    diff_opt(
        &p.num_ilvl,
        &t.num_ilvl,
        ParagraphPropsMask::NUM_ILVL,
        &mut o.num_ilvl,
        ch,
        cl,
    );
    diff_opt(
        &p.outline_lvl,
        &t.outline_lvl,
        ParagraphPropsMask::OUTLINE_LVL,
        &mut o.outline_lvl,
        ch,
        cl,
    );
}

fn diff_para_spacing_indent(
    p: &ParagraphProps,
    t: &ParagraphProps,
    o: &mut ParagraphProps,
    ch: &mut ParagraphPropsMask,
    cl: &mut ParagraphPropsMask,
) {
    diff_opt(
        &p.space_before,
        &t.space_before,
        ParagraphPropsMask::SPACE_BEFORE,
        &mut o.space_before,
        ch,
        cl,
    );
    diff_opt(
        &p.space_after,
        &t.space_after,
        ParagraphPropsMask::SPACE_AFTER,
        &mut o.space_after,
        ch,
        cl,
    );
    diff_opt(
        &p.line_rule,
        &t.line_rule,
        ParagraphPropsMask::LINE_RULE,
        &mut o.line_rule,
        ch,
        cl,
    );
    diff_opt(
        &p.line_spacing_auto,
        &t.line_spacing_auto,
        ParagraphPropsMask::LINE_SPACING_AUTO,
        &mut o.line_spacing_auto,
        ch,
        cl,
    );
    diff_opt(
        &p.line_spacing_twip,
        &t.line_spacing_twip,
        ParagraphPropsMask::LINE_SPACING_TWIP,
        &mut o.line_spacing_twip,
        ch,
        cl,
    );
    diff_opt(
        &p.indent_left,
        &t.indent_left,
        ParagraphPropsMask::INDENT_LEFT,
        &mut o.indent_left,
        ch,
        cl,
    );
    diff_opt(
        &p.indent_right,
        &t.indent_right,
        ParagraphPropsMask::INDENT_RIGHT,
        &mut o.indent_right,
        ch,
        cl,
    );
    diff_opt(
        &p.indent_first_line,
        &t.indent_first_line,
        ParagraphPropsMask::INDENT_FIRST_LINE,
        &mut o.indent_first_line,
        ch,
        cl,
    );
    diff_opt(
        &p.indent_hanging,
        &t.indent_hanging,
        ParagraphPropsMask::INDENT_HANGING,
        &mut o.indent_hanging,
        ch,
        cl,
    );
    diff_opt(
        &p.justification,
        &t.justification,
        ParagraphPropsMask::JUSTIFICATION,
        &mut o.justification,
        ch,
        cl,
    );
}

fn diff_para_borders_and_typo(
    p: &ParagraphProps,
    t: &ParagraphProps,
    o: &mut ParagraphProps,
    ch: &mut ParagraphPropsMask,
    cl: &mut ParagraphPropsMask,
) {
    diff_para_borders(
        p.borders.as_ref(),
        t.borders.as_ref(),
        &mut o.borders,
        ch,
        cl,
    );
    diff_opt(
        &p.shading_fill_hex,
        &t.shading_fill_hex,
        ParagraphPropsMask::SHADING,
        &mut o.shading_fill_hex,
        ch,
        cl,
    );
    if p.tabs != t.tabs {
        o.tabs = t.tabs.clone();
        ch.insert(ParagraphPropsMask::TABS);
    }
    diff_opt(
        &p.frame_pr,
        &t.frame_pr,
        ParagraphPropsMask::FRAME_PR,
        &mut o.frame_pr,
        ch,
        cl,
    );
    diff_opt(
        &p.suppress_line_numbers,
        &t.suppress_line_numbers,
        ParagraphPropsMask::SUPPRESS_LINE_NUMBERS,
        &mut o.suppress_line_numbers,
        ch,
        cl,
    );
    diff_opt(
        &p.suppress_auto_hyphens,
        &t.suppress_auto_hyphens,
        ParagraphPropsMask::SUPPRESS_AUTO_HYPHENS,
        &mut o.suppress_auto_hyphens,
        ch,
        cl,
    );
    diff_opt(
        &p.bidi,
        &t.bidi,
        ParagraphPropsMask::BIDI,
        &mut o.bidi,
        ch,
        cl,
    );
    diff_opt(
        &p.kinsoku,
        &t.kinsoku,
        ParagraphPropsMask::KINSOKU,
        &mut o.kinsoku,
        ch,
        cl,
    );
    diff_opt(
        &p.overflow_punct,
        &t.overflow_punct,
        ParagraphPropsMask::OVERFLOW_PUNCT,
        &mut o.overflow_punct,
        ch,
        cl,
    );
    diff_opt(
        &p.top_line_punct,
        &t.top_line_punct,
        ParagraphPropsMask::TOP_LINE_PUNCT,
        &mut o.top_line_punct,
        ch,
        cl,
    );
    diff_opt(
        &p.auto_space_de,
        &t.auto_space_de,
        ParagraphPropsMask::AUTO_SPACE_DE,
        &mut o.auto_space_de,
        ch,
        cl,
    );
    diff_opt(
        &p.auto_space_dn,
        &t.auto_space_dn,
        ParagraphPropsMask::AUTO_SPACE_DN,
        &mut o.auto_space_dn,
        ch,
        cl,
    );
}

fn diff_para_borders(
    pb: Option<&ParagraphBorders>,
    tb: Option<&ParagraphBorders>,
    dst: &mut Option<ParagraphBorders>,
    ch: &mut ParagraphPropsMask,
    cl: &mut ParagraphPropsMask,
) {
    if pb == tb {
        return;
    }
    let def = ParagraphBorders::default();
    let p = pb.unwrap_or(&def);
    let t = tb.unwrap_or(&def);
    let mut out = ParagraphBorders::default();
    let mut any = false;
    let mut edge = |pe: &Option<docx4_model::ModelBorderEdge>,
                    te: &Option<docx4_model::ModelBorderEdge>,
                    bit: u64,
                    de: &mut Option<docx4_model::ModelBorderEdge>| {
        if pe != te {
            if te.is_some() {
                *de = te.clone();
                ch.insert(bit);
                any = true;
            } else {
                cl.insert(bit);
            }
        }
    };
    edge(&p.top, &t.top, ParagraphPropsMask::BORDER_TOP, &mut out.top);
    edge(
        &p.bottom,
        &t.bottom,
        ParagraphPropsMask::BORDER_BOTTOM,
        &mut out.bottom,
    );
    edge(
        &p.left,
        &t.left,
        ParagraphPropsMask::BORDER_LEFT,
        &mut out.left,
    );
    edge(
        &p.right,
        &t.right,
        ParagraphPropsMask::BORDER_RIGHT,
        &mut out.right,
    );
    edge(
        &p.between,
        &t.between,
        ParagraphPropsMask::BORDER_BETWEEN,
        &mut out.between,
    );
    edge(&p.bar, &t.bar, ParagraphPropsMask::BORDER_BAR, &mut out.bar);
    if any {
        *dst = Some(out);
    }
}

/// Computes the minimal `RunProps` delta that derives `target` from `parent`.
pub fn diff_run_props(parent: &RunProps, target: &RunProps) -> RunStyleDelta {
    let mut out = RunProps::default();
    let mut changed = RunPropsMask::empty();
    let mut cleared = RunPropsMask::empty();

    let p_tog = sync_legacy_toggles_mask(parent);
    let t_tog = sync_legacy_toggles_mask(target);
    let toggle_xor_bits = p_tog.values() ^ t_tog.values();
    if toggle_xor_bits != 0 {
        out.toggles = ToggleBitset16::from_parts(toggle_xor_bits, toggle_xor_bits);
        changed.insert((toggle_xor_bits as u64) << 6);
    }

    diff_run_fonts(
        parent.fonts.as_ref(),
        target.fonts.as_ref(),
        &mut out.fonts,
        &mut changed,
        &mut cleared,
    );
    diff_run_scalars(parent, target, &mut out, &mut changed, &mut cleared);

    RunStyleDelta {
        changed_mask: changed,
        cleared_mask: cleared,
        toggle_xor_bits,
        minimal_props: out,
    }
}

fn diff_run_fonts(
    pf: Option<&FontSlots>,
    tf: Option<&FontSlots>,
    dst: &mut Option<FontSlots>,
    ch: &mut RunPropsMask,
    cl: &mut RunPropsMask,
) {
    if pf == tf {
        return;
    }
    let def = FontSlots::default();
    let p = pf.unwrap_or(&def);
    let t = tf.unwrap_or(&def);
    let mut out = FontSlots::default();
    let mut any = false;
    any |= diff_font_slot_pair(
        &p.ascii,
        &p.ascii_theme,
        &t.ascii,
        &t.ascii_theme,
        &mut out.ascii,
        &mut out.ascii_theme,
        RunPropsMask::FONT_ASCII,
        ch,
        cl,
    );
    any |= diff_font_slot_pair(
        &p.h_ansi,
        &p.h_ansi_theme,
        &t.h_ansi,
        &t.h_ansi_theme,
        &mut out.h_ansi,
        &mut out.h_ansi_theme,
        RunPropsMask::FONT_H_ANSI,
        ch,
        cl,
    );
    any |= diff_font_slot_pair(
        &p.east_asia,
        &p.east_asia_theme,
        &t.east_asia,
        &t.east_asia_theme,
        &mut out.east_asia,
        &mut out.east_asia_theme,
        RunPropsMask::FONT_EAST_ASIA,
        ch,
        cl,
    );
    any |= diff_font_slot_pair(
        &p.cs,
        &p.cs_theme,
        &t.cs,
        &t.cs_theme,
        &mut out.cs,
        &mut out.cs_theme,
        RunPropsMask::FONT_CS,
        ch,
        cl,
    );
    if p.hint != t.hint {
        if t.hint.is_some() {
            out.hint = t.hint.clone();
            ch.insert(RunPropsMask::FONT_HINT);
            any = true;
        } else {
            cl.insert(RunPropsMask::FONT_HINT);
        }
    }
    if any {
        *dst = Some(out);
    }
}

#[allow(clippy::too_many_arguments)]
fn diff_font_slot_pair(
    p_name: &Option<String>,
    p_theme: &Option<String>,
    t_name: &Option<String>,
    t_theme: &Option<String>,
    o_name: &mut Option<String>,
    o_theme: &mut Option<String>,
    bit: u64,
    ch: &mut RunPropsMask,
    cl: &mut RunPropsMask,
) -> bool {
    if p_name == t_name && p_theme == t_theme {
        return false;
    }
    if t_name.is_some() || t_theme.is_some() {
        *o_name = t_name.clone();
        *o_theme = t_theme.clone();
        ch.insert(bit);
        true
    } else {
        cl.insert(bit);
        false
    }
}

fn diff_run_opt<T: PartialEq + Clone>(
    p: &Option<T>,
    t: &Option<T>,
    bit: u64,
    dst: &mut Option<T>,
    ch: &mut RunPropsMask,
    cl: &mut RunPropsMask,
) {
    if p != t {
        if t.is_some() {
            *dst = t.clone();
            ch.insert(bit);
        } else {
            cl.insert(bit);
        }
    }
}

fn diff_run_scalars(
    p: &RunProps,
    t: &RunProps,
    o: &mut RunProps,
    ch: &mut RunPropsMask,
    cl: &mut RunPropsMask,
) {
    diff_run_opt(
        &p.size_hps,
        &t.size_hps,
        RunPropsMask::SIZE_HPS,
        &mut o.size_hps,
        ch,
        cl,
    );
    diff_run_opt(
        &p.size_cs_hps,
        &t.size_cs_hps,
        RunPropsMask::SIZE_CS_HPS,
        &mut o.size_cs_hps,
        ch,
        cl,
    );
    let color_eq = p.color_hex == t.color_hex
        && p.theme_color == t.theme_color
        && p.theme_tint == t.theme_tint
        && p.theme_shade == t.theme_shade;
    if !color_eq {
        if t.color_hex.is_some() || t.theme_color.is_some() {
            o.color_hex = t.color_hex.clone();
            o.theme_color = t.theme_color.clone();
            o.theme_tint = t.theme_tint;
            o.theme_shade = t.theme_shade;
            ch.insert(RunPropsMask::COLOR);
        } else {
            cl.insert(RunPropsMask::COLOR);
        }
    }
    diff_run_opt(
        &p.underline,
        &t.underline,
        RunPropsMask::UNDERLINE,
        &mut o.underline,
        ch,
        cl,
    );
    diff_run_opt(
        &p.vert_align,
        &t.vert_align,
        RunPropsMask::VERT_ALIGN,
        &mut o.vert_align,
        ch,
        cl,
    );
    diff_run_opt(
        &p.highlight,
        &t.highlight,
        RunPropsMask::HIGHLIGHT,
        &mut o.highlight,
        ch,
        cl,
    );
    diff_run_opt(
        &p.shading_fill_hex,
        &t.shading_fill_hex,
        RunPropsMask::SHADING,
        &mut o.shading_fill_hex,
        ch,
        cl,
    );
    diff_run_opt(
        &p.char_spacing_twip,
        &t.char_spacing_twip,
        RunPropsMask::CHAR_SPACING,
        &mut o.char_spacing_twip,
        ch,
        cl,
    );
    diff_run_opt(
        &p.char_scale_pct,
        &t.char_scale_pct,
        RunPropsMask::CHAR_SCALE,
        &mut o.char_scale_pct,
        ch,
        cl,
    );
}

/// Computes the minimal delta of `style_id` relative to its effective parent style chain.
pub fn compute_minimal_style_delta(sheet: &StyleSheet, style_id: &str) -> Option<StyleDiff> {
    let sd = sheet.styles.get(style_id)?;
    let parent_eff = sd
        .based_on
        .as_deref()
        .map(|pid| effective_style_props(sheet, pid))
        .unwrap_or_else(|| (sheet.doc_default_p.clone(), sheet.doc_default_r.clone()));
    let self_eff = effective_style_props(sheet, style_id);
    Some(StyleDiff {
        style_id: sd.style_id.clone(),
        parent_id: sd.based_on.clone(),
        paragraph: diff_paragraph_props(&parent_eff.0, &self_eff.0),
        run: diff_run_props(&parent_eff.1, &self_eff.1),
    })
}

/// Rebases `style_id` onto `new_parent_id`, returning a minimized `StyleDef` with identical effective properties.
pub fn rebase_style_onto(
    sheet: &StyleSheet,
    style_id: &str,
    new_parent_id: Option<&str>,
) -> Option<StyleDef> {
    let sd = sheet.styles.get(style_id)?;
    let self_eff = effective_style_props(sheet, style_id);
    let new_parent_eff = new_parent_id
        .map(|pid| effective_style_props(sheet, pid))
        .unwrap_or_else(|| (sheet.doc_default_p.clone(), sheet.doc_default_r.clone()));
    let p_delta = diff_paragraph_props(&new_parent_eff.0, &self_eff.0);
    let r_delta = diff_run_props(&new_parent_eff.1, &self_eff.1);
    Some(StyleDef {
        style_id: sd.style_id.clone(),
        kind: sd.kind,
        based_on: new_parent_id.map(str::to_string),
        is_default: sd.is_default,
        p_pr: p_delta.minimal_props,
        r_pr: r_delta.minimal_props,
        table_conditionals: sd.table_conditionals.clone(),
    })
}

fn effective_style_props(sheet: &StyleSheet, style_id: &str) -> (ParagraphProps, RunProps) {
    let mut p_acc = sheet.doc_default_p.clone();
    let mut r_acc = sheet.doc_default_r.clone();
    let chain = resolve_style_chain_checked(sheet, style_id);
    for id in &chain.ordered_ids {
        if let Some(sd) = sheet.styles.get(id) {
            crate::merge_p_pr(&mut p_acc, &sd.p_pr);
            crate::merge_r_pr_plain(&mut r_acc, &sd.r_pr);
        }
    }
    (p_acc, r_acc)
}
