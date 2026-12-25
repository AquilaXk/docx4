// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::{AabbTwip, Twip};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedTextboxFrame {
    pub chain_id: u32,
    pub seq: u32,
    pub page_index: usize,
    pub content_box: AabbTwip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowedFrameAllocation {
    pub chain_id: u32,
    pub seq: u32,
    pub page_index: usize,
    pub line_range: (usize, usize),
    pub overflowed_tail_lines: usize,
}

pub fn flow_story_lines_across_linked_frames(
    chain_id: u32,
    frames: &[LinkedTextboxFrame],
    story_line_heights: &[Twip],
) -> Vec<FlowedFrameAllocation> {
    let mut matching: Vec<&LinkedTextboxFrame> =
        frames.iter().filter(|f| f.chain_id == chain_id).collect();
    matching.sort_by_key(|f| f.seq);

    let mut seen_seq = BTreeMap::new();
    matching.retain(|f| seen_seq.insert(f.seq, true).is_none());

    let mut out = Vec::with_capacity(matching.len());
    let mut line_idx = 0usize;

    for (f_pos, frame) in matching.iter().enumerate() {
        let cap_h = (frame.content_box.max_y.0 - frame.content_box.min_y.0).max(120);
        let start = line_idx;
        let mut used_h = 0i32;

        while line_idx < story_line_heights.len() {
            let lh = story_line_heights[line_idx].0.max(60);
            if line_idx > start && used_h + lh > cap_h {
                break;
            }
            used_h += lh;
            line_idx += 1;
            if used_h >= cap_h {
                break;
            }
        }

        let rem_overflow = if f_pos + 1 == matching.len() {
            story_line_heights.len().saturating_sub(line_idx)
        } else {
            0
        };
        out.push(FlowedFrameAllocation {
            chain_id,
            seq: frame.seq,
            page_index: frame.page_index,
            line_range: (start, line_idx),
            overflowed_tail_lines: rem_overflow,
        });
    }
    out
}
