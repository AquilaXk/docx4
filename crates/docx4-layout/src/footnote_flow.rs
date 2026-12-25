// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::Twip;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FootnoteSeparatorKind {
    NormalSeparator,
    ContinuationSeparator,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootnoteInputBlock {
    pub note_id: i32,
    pub anchor_body_line_index: usize,
    pub line_heights_twip: Vec<Twip>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedFootnoteChunk {
    pub note_id: i32,
    pub line_range: (usize, usize),
    pub is_continuation_from_prev_page: bool,
    pub continues_to_next_page: bool,
    pub height_twip: Twip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageFootnoteAllocation {
    pub body_line_range: (usize, usize),
    pub separator: Option<FootnoteSeparatorKind>,
    pub has_continuation_notice: bool,
    pub footnote_chunks: Vec<PlacedFootnoteChunk>,
    pub total_footnote_area_height: Twip,
}

pub fn paginate_body_with_split_footnotes(
    body_line_heights: &[Twip],
    notes: &[FootnoteInputBlock],
    page_printable_height: Twip,
    separator_height: Twip,
    continuation_notice_height: Twip,
) -> Vec<PageFootnoteAllocation> {
    let max_page_h = page_printable_height.0.max(1440);
    let sep_h = separator_height.0.max(120);
    let notice_h = continuation_notice_height.0.max(0);

    let mut pages = Vec::new();
    let mut body_idx = 0usize;
    let mut carry_note: Option<(i32, Vec<Twip>, usize)> = None;

    while body_idx < body_line_heights.len() || carry_note.is_some() {
        let mut used_body_h = 0i32;
        let mut used_note_h = 0i32;
        let mut chunks: Vec<PlacedFootnoteChunk> = Vec::new();
        let mut sep_kind: Option<FootnoteSeparatorKind> = None;
        let mut has_notice = false;

        if let Some((nid, lines, start_ln)) = carry_note.take() {
            sep_kind = Some(FootnoteSeparatorKind::ContinuationSeparator);
            used_note_h += sep_h;
            let max_carry_budget = (max_page_h * 3) / 4;
            let mut end_ln = start_ln;
            let mut chunk_h = 0i32;
            while end_ln < lines.len() {
                let lh = lines[end_ln].0.max(120);
                if end_ln > start_ln && used_note_h + chunk_h + lh + notice_h > max_carry_budget {
                    break;
                }
                chunk_h += lh;
                end_ln += 1;
            }
            let still_more = end_ln < lines.len();
            if still_more {
                has_notice = notice_h > 0;
                used_note_h += notice_h;
            }
            used_note_h += chunk_h;
            chunks.push(PlacedFootnoteChunk {
                note_id: nid,
                line_range: (start_ln, end_ln),
                is_continuation_from_prev_page: true,
                continues_to_next_page: still_more,
                height_twip: Twip(chunk_h),
            });
            if still_more {
                carry_note = Some((nid, lines, end_ln));
            }
        }

        let body_start = body_idx;
        while body_idx < body_line_heights.len() && carry_note.is_none() {
            let blh = body_line_heights[body_idx].0.max(120);
            let triggered: Vec<&FootnoteInputBlock> = notes
                .iter()
                .filter(|n| n.anchor_body_line_index == body_idx)
                .collect();

            let add_sep = if !triggered.is_empty() && sep_kind.is_none() {
                sep_h
            } else {
                0
            };
            let min_first_note_lines: i32 = triggered
                .iter()
                .map(|n| {
                    n.line_heights_twip
                        .first()
                        .map(|h| h.0.max(120))
                        .unwrap_or(0)
                })
                .sum();

            if body_idx > body_start
                && used_body_h + blh + used_note_h + add_sep + min_first_note_lines > max_page_h
            {
                break;
            }

            used_body_h += blh;
            if add_sep > 0 {
                sep_kind = Some(FootnoteSeparatorKind::NormalSeparator);
                used_note_h += add_sep;
            }

            for tn in triggered {
                if tn.line_heights_twip.is_empty() {
                    continue;
                }
                let full_nh: i32 = tn.line_heights_twip.iter().map(|h| h.0.max(120)).sum();
                let rem = max_page_h - used_body_h - used_note_h;
                if full_nh <= rem {
                    used_note_h += full_nh;
                    chunks.push(PlacedFootnoteChunk {
                        note_id: tn.note_id,
                        line_range: (0, tn.line_heights_twip.len()),
                        is_continuation_from_prev_page: false,
                        continues_to_next_page: false,
                        height_twip: Twip(full_nh),
                    });
                } else {
                    let mut end_ln = 0usize;
                    let mut chunk_h = 0i32;
                    while end_ln < tn.line_heights_twip.len() {
                        let lh = tn.line_heights_twip[end_ln].0.max(120);
                        if end_ln > 0 && chunk_h + lh + notice_h > rem {
                            break;
                        }
                        chunk_h += lh;
                        end_ln += 1;
                    }
                    has_notice = notice_h > 0;
                    used_note_h += chunk_h + notice_h;
                    chunks.push(PlacedFootnoteChunk {
                        note_id: tn.note_id,
                        line_range: (0, end_ln),
                        is_continuation_from_prev_page: false,
                        continues_to_next_page: end_ln < tn.line_heights_twip.len(),
                        height_twip: Twip(chunk_h),
                    });
                    if end_ln < tn.line_heights_twip.len() {
                        carry_note = Some((tn.note_id, tn.line_heights_twip.clone(), end_ln));
                        break;
                    }
                }
            }
            body_idx += 1;
        }

        pages.push(PageFootnoteAllocation {
            body_line_range: (body_start, body_idx),
            separator: sep_kind,
            has_continuation_notice: has_notice,
            footnote_chunks: chunks,
            total_footnote_area_height: Twip(used_note_h),
        });
    }
    pages
}
