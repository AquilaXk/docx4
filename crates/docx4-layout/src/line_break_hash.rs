// SPDX-License-Identifier: MIT OR Apache-2.0
//! Line-box metrics, CJK/Kinsoku/UAX #14 break predicates, and FxHash64 block fingerprinting.

#[allow(unused_imports)]
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};

use docx4_model::{Block, InlineNode, LineRule, Paragraph, Run, RunItem};
use docx4_style::ResolvedParagraphStyle;
use docx4_units::Twip;
use docx4_xml::{XmlElement, XmlNode};

pub(crate) fn compute_word_line_box(
    p_style: &ResolvedParagraphStyle,
    max_asc: Twip,
    combined_h: Twip,
    tallest_single_run_h: Twip,
    doc_grid_pitch: Option<Twip>,
) -> (Twip, Twip) {
    match p_style.line_rule {
        LineRule::Exact => {
            let h = p_style.line_twip.0.max(20);
            let base = ((h * max_asc.0) / combined_h.0.max(1)).min(h);
            (Twip(h), Twip(base))
        }
        LineRule::AtLeast => {
            let raw = combined_h.0.max(p_style.line_twip.0);
            let snapped = if p_style.snap_to_grid {
                match doc_grid_pitch {
                    Some(pitch) => Twip(raw).snap_up_to_grid(pitch).0,
                    None => raw,
                }
            } else {
                raw
            };
            let extra = (snapped - combined_h.0).max(0);
            (Twip(snapped), Twip(max_asc.0 + extra / 2))
        }
        LineRule::Auto => {
            let extra_mult =
                ((tallest_single_run_h.0 as i64) * ((p_style.line_auto.0 - 240) as i64)) / 240;
            let raw = (combined_h.0 + (extra_mult as i32)).max(20);
            let snapped = if p_style.snap_to_grid {
                match doc_grid_pitch {
                    Some(pitch) => Twip(raw).snap_up_to_grid(pitch).0,
                    None => raw,
                }
            } else {
                raw
            };
            let grid_pad = (snapped - raw).max(0);
            (Twip(snapped), Twip(max_asc.0 + grid_pad / 2))
        }
    }
}

pub(crate) fn is_rtl_bidi_char(ch: char) -> bool {
    let u = ch as u32;
    (0x0590..=0x08FF).contains(&u) || (0xFB1D..=0xFEFF).contains(&u)
}

pub(crate) fn is_break_opportunity_with_policies(
    cur: char,
    next: Option<char>,
    korean_word_wrap: bool,
    kinsoku_enabled: bool,
    word_compat_slash: bool,
) -> bool {
    if cur == '\u{FFFC}' || cur == '\t' {
        return true;
    }
    let kin_pol = crate::kinsoku::KinsokuPolicy {
        enabled: kinsoku_enabled,
        ..crate::kinsoku::KinsokuPolicy::default()
    };
    if let Some(n) = next {
        if cur == ' ' {
            return !matches!(
                n,
                ' ' | '\u{00A0}' | '\u{202F}' | '\u{2007}' | '\u{2060}' | '\u{FEFF}'
            );
        }
        if kinsoku_enabled
            && (crate::kinsoku::is_leading_prohibited(n, &kin_pol)
                || crate::kinsoku::is_trailing_prohibited(cur, &kin_pol)
                || is_kinsoku_non_starter(n)
                || is_kinsoku_non_ender(cur))
        {
            return false;
        }
        if cur == '/' || (cur == '.' && n == '(') {
            return false;
        }
        if cur == '-' && (n.is_ascii_digit() || n == '-') {
            return true;
        }
        if is_hangul_syllable(cur) {
            return !korean_word_wrap;
        }
        if korean_word_wrap
            && is_hangul_syllable(n)
            && (cur.is_ascii_alphanumeric() || cur == '-' || cur == '.')
        {
            return false;
        }
        let c1 = crate::linebreak_uax14::classify_uax14_char(cur);
        let c2 = crate::linebreak_uax14::classify_uax14_char(n);
        if matches!(
            crate::linebreak_uax14::pair_break_rule(c1, c2, word_compat_slash),
            crate::linebreak_uax14::BreakAction::Mandatory
                | crate::linebreak_uax14::BreakAction::DirectAllowed
        ) {
            return true;
        }
    }
    if is_han_ideograph(cur) || is_japanese_kana(cur) {
        return true;
    }
    if is_hangul_syllable(cur) {
        return !korean_word_wrap;
    }
    false
}

pub(crate) fn is_hangul_syllable(ch: char) -> bool {
    let u = ch as u32;
    (0xAC00..=0xD7AF).contains(&u) || (0x1100..=0x11FF).contains(&u)
}

pub(crate) fn is_han_ideograph(ch: char) -> bool {
    let u = ch as u32;
    (0x4E00..=0x9FFF).contains(&u) || (0x3400..=0x4DBF).contains(&u)
}

pub(crate) fn is_japanese_kana(ch: char) -> bool {
    let u = ch as u32;
    (0x3040..=0x30FF).contains(&u)
}

pub(crate) fn is_fullwidth_cjk_or_hangul(ch: char) -> bool {
    is_hangul_syllable(ch) || is_han_ideograph(ch) || is_japanese_kana(ch)
}

pub(crate) fn is_kinsoku_non_starter(ch: char) -> bool {
    matches!(
        ch,
        ')' | ']'
            | '}'
            | ','
            | '.'
            | '!'
            | '?'
            | ':'
            | ';'
            | '。'
            | '、'
            | '」'
            | '』'
            | '】'
            | 'ー'
    )
}

pub(crate) fn is_kinsoku_non_ender(ch: char) -> bool {
    matches!(ch, '(' | '[' | '{' | '「' | '『' | '【')
}

pub(crate) struct FxHasher64(u64);

impl FxHasher64 {
    #[inline]
    pub(crate) fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher for FxHasher64 {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        let (chunks, remainder) = bytes.as_chunks::<8>();
        for &c in chunks {
            let w = u64::from_le_bytes(c);
            h = (h.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        for &b in remainder {
            h = (h.rotate_left(5) ^ (b as u64)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        self.0 = h;
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }

    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.write_u64(i as u32 as u64);
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.write_u64(i as u64);
    }
}

pub(crate) fn hash_xml_element(el: &XmlElement, h: &mut impl Hasher) {
    el.qname.hash(h);
    el.attrs.len().hash(h);
    for (k, v) in &el.attrs {
        k.hash(h);
        v.hash(h);
    }
    el.children.len().hash(h);
    for ch in &el.children {
        match ch {
            XmlNode::Element(sub) => {
                0u8.hash(h);
                hash_xml_element(sub, h);
            }
            XmlNode::Text(t) => {
                1u8.hash(h);
                t.hash(h);
            }
        }
    }
}

pub(crate) fn hash_run_items(runs: &[Run], h: &mut impl Hasher) {
    runs.len().hash(h);
    for r in runs {
        r.props.style_id.hash(h);
        r.props.toggles.0.hash(h);
        r.props.size_hps.map(|x| x.0).hash(h);
        r.props.size_cs_hps.map(|x| x.0).hash(h);
        r.props.color_hex.hash(h);
        r.props.theme_color.hash(h);
        if let Some(f) = &r.props.fonts {
            f.ascii.hash(h);
            f.east_asia.hash(h);
        }
        r.items.len().hash(h);
        for item in &r.items {
            match item {
                RunItem::Text(t) => {
                    0u8.hash(h);
                    t.hash(h);
                }
                RunItem::DeletedText(t) => {
                    1u8.hash(h);
                    t.hash(h);
                }
                RunItem::FootnoteReference { id, .. } => {
                    2u8.hash(h);
                    id.hash(h);
                }
                RunItem::EndnoteReference { id, .. } => {
                    3u8.hash(h);
                    id.hash(h);
                }
                RunItem::CommentReference { id, .. } => {
                    4u8.hash(h);
                    id.hash(h);
                }
                RunItem::Tab => 5u8.hash(h),
                RunItem::Break(k) => {
                    6u8.hash(h);
                    k.hash(h);
                }
                RunItem::Opaque(el) => {
                    7u8.hash(h);
                    hash_xml_element(el, h);
                }
            }
        }
    }
}

pub(crate) fn hash_paragraph_into(p: &Paragraph, pitch: Option<Twip>, h: &mut impl Hasher) {
    p.summary_mask.0.hash(h);
    p.props.style_id.hash(h);
    p.props.keep_next.hash(h);
    p.props.keep_lines.hash(h);
    p.props.page_break_before.hash(h);
    p.props.widow_control.hash(h);
    p.props.word_wrap.hash(h);
    p.props.snap_to_grid.hash(h);
    p.props.contextual_spacing.hash(h);
    p.props.num_id.hash(h);
    p.props.num_ilvl.hash(h);
    p.props.outline_lvl.hash(h);
    p.props.space_before.map(|x| x.0).hash(h);
    p.props.space_after.map(|x| x.0).hash(h);
    p.props.line_spacing_auto.map(|x| x.0).hash(h);
    p.props.line_spacing_twip.map(|x| x.0).hash(h);
    (p.props.line_rule.map(|r| r as u8)).hash(h);
    p.props.indent_left.map(|x| x.0).hash(h);
    p.props.indent_right.map(|x| x.0).hash(h);
    p.props.indent_first_line.map(|x| x.0).hash(h);
    p.props.indent_hanging.map(|x| x.0).hash(h);
    (p.props.justification.map(|j| j as u8)).hash(h);
    pitch.map(|x| x.0).hash(h);

    p.inlines.len().hash(h);
    for node in &p.inlines {
        match node {
            InlineNode::Run(r) => {
                0u8.hash(h);
                hash_run_items(std::slice::from_ref(r), h);
            }
            InlineNode::Inserted { meta, runs, .. } => {
                1u8.hash(h);
                meta.author.hash(h);
                hash_run_items(runs, h);
            }
            InlineNode::Deleted { meta, runs, .. } => {
                2u8.hash(h);
                meta.author.hash(h);
                hash_run_items(runs, h);
            }
            InlineNode::MovedFrom { meta, runs, .. } => {
                3u8.hash(h);
                meta.author.hash(h);
                hash_run_items(runs, h);
            }
            InlineNode::MovedTo { meta, runs, .. } => {
                4u8.hash(h);
                meta.author.hash(h);
                hash_run_items(runs, h);
            }
            InlineNode::BookmarkStart { id, name, .. } => {
                5u8.hash(h);
                id.hash(h);
                name.hash(h);
            }
            InlineNode::BookmarkEnd { id, .. } => {
                6u8.hash(h);
                id.hash(h);
            }
            InlineNode::CommentRangeStart { id, .. } => {
                7u8.hash(h);
                id.hash(h);
            }
            InlineNode::CommentRangeEnd { id, .. } => {
                8u8.hash(h);
                id.hash(h);
            }
            InlineNode::Hyperlink(hl) => {
                10u8.hash(h);
                hl.r_id.hash(h);
                hl.anchor.hash(h);
                hash_inline_slice(&hl.children, h);
            }
            InlineNode::SimpleField(fld) => {
                11u8.hash(h);
                fld.instr.hash(h);
                hash_inline_slice(&fld.children, h);
            }
            InlineNode::Sdt(sdt) => {
                12u8.hash(h);
                if let Some(pr) = &sdt.sdt_pr {
                    hash_xml_element(pr, h);
                }
                hash_inline_slice(&sdt.children, h);
            }
            InlineNode::SmartTag(st) => {
                13u8.hash(h);
                st.element.hash(h);
                hash_inline_slice(&st.children, h);
            }
            InlineNode::Opaque(el) => {
                9u8.hash(h);
                hash_xml_element(el, h);
            }
        }
    }
}

fn hash_inline_slice(inlines: &[InlineNode], h: &mut impl Hasher) {
    inlines.len().hash(h);
    for node in inlines {
        match node {
            InlineNode::Run(r) => {
                0u8.hash(h);
                hash_run_items(std::slice::from_ref(r), h);
            }
            InlineNode::Inserted { meta, runs, .. } => {
                1u8.hash(h);
                meta.author.hash(h);
                hash_run_items(runs, h);
            }
            InlineNode::Deleted { meta, runs, .. } => {
                2u8.hash(h);
                meta.author.hash(h);
                hash_run_items(runs, h);
            }
            InlineNode::MovedFrom { meta, runs, .. } => {
                3u8.hash(h);
                meta.author.hash(h);
                hash_run_items(runs, h);
            }
            InlineNode::MovedTo { meta, runs, .. } => {
                4u8.hash(h);
                meta.author.hash(h);
                hash_run_items(runs, h);
            }
            InlineNode::BookmarkStart { id, name, .. } => {
                5u8.hash(h);
                id.hash(h);
                name.hash(h);
            }
            InlineNode::BookmarkEnd { id, .. } => {
                6u8.hash(h);
                id.hash(h);
            }
            InlineNode::CommentRangeStart { id, .. } => {
                7u8.hash(h);
                id.hash(h);
            }
            InlineNode::CommentRangeEnd { id, .. } => {
                8u8.hash(h);
                id.hash(h);
            }
            InlineNode::Hyperlink(hl) => {
                10u8.hash(h);
                hl.r_id.hash(h);
                hl.anchor.hash(h);
                hash_inline_slice(&hl.children, h);
            }
            InlineNode::SimpleField(fld) => {
                11u8.hash(h);
                fld.instr.hash(h);
                hash_inline_slice(&fld.children, h);
            }
            InlineNode::Sdt(sdt) => {
                12u8.hash(h);
                hash_inline_slice(&sdt.children, h);
            }
            InlineNode::SmartTag(st) => {
                13u8.hash(h);
                st.element.hash(h);
                hash_inline_slice(&st.children, h);
            }
            InlineNode::Opaque(el) => {
                9u8.hash(h);
                hash_xml_element(el, h);
            }
        }
    }
}

pub(crate) fn hash_block_into(b: &Block, pitch: Option<Twip>, h: &mut impl Hasher) {
    match b {
        Block::Paragraph(p) => {
            1u8.hash(h);
            hash_paragraph_into(p, pitch, h);
        }
        Block::Table(t) => {
            2u8.hash(h);
            t.summary_mask.0.hash(h);
            for w in &t.tbl_grid {
                w.0.hash(h);
            }
            t.rows.len().hash(h);
            for r in &t.rows {
                r.is_header.hash(h);
                r.cant_split.hash(h);
                r.cells.len().hash(h);
                for c in &r.cells {
                    c.width_twip.map(|x| x.0).hash(h);
                    c.shading_fill_hex.hash(h);
                    c.grid_span.hash(h);
                    (c.v_merge.map(|v| v as u8)).hash(h);
                    (c.v_align as u8).hash(h);
                    for cb in &c.blocks {
                        hash_block_into(cb, pitch, h);
                    }
                }
            }
        }
        Block::Sdt(sdt) => {
            4u8.hash(h);
            sdt.summary_mask.0.hash(h);
            sdt.blocks.len().hash(h);
            for cb in &sdt.blocks {
                hash_block_into(cb, pitch, h);
            }
        }
        Block::Opaque(el) => {
            3u8.hash(h);
            hash_xml_element(el, h);
        }
    }
}

#[inline]
pub(crate) fn mix_cached_block_hash(base_hash: u64, pitch: Option<Twip>) -> u64 {
    let p_bits = match pitch {
        Some(t) => (t.0 as u32 as u64) | (1u64 << 32),
        None => 0,
    };
    (base_hash.rotate_left(5) ^ p_bits).wrapping_mul(0x517c_c1b7_2722_0a95)
}

#[inline]
pub(crate) fn hash_block_fast(b: &Block, pitch: Option<Twip>) -> u64 {
    match b {
        Block::Paragraph(p) if p.content_hash != 0 => mix_cached_block_hash(p.content_hash, pitch),
        Block::Table(t) if t.content_hash != 0 => mix_cached_block_hash(t.content_hash, pitch),
        _ => {
            let mut h = FxHasher64::new();
            hash_block_into(b, pitch, &mut h);
            h.finish()
        }
    }
}
