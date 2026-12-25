// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_shaping::arabic_join::shape_arabic_logical_run;
use docx4_shaping::bidi_uax9::{resolve_paragraph_bidi, ParagraphDirection};
use docx4_units::Twip;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KashidaScale {
    None,
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BidiVisualCluster {
    pub logical_index: usize,
    pub visual_x_twip: Twip,
    pub width_twip: Twip,
    pub level: u8,
    pub text: String,
    pub kashida_elongation_twip: Twip,
}

pub fn layout_bidi_visual_line(
    logical_clusters: &[(String, Twip)],
    explicit_rtl_para: Option<bool>,
    line_left_twip: Twip,
    target_justify_width: Option<Twip>,
    kashida_mode: KashidaScale,
) -> Vec<BidiVisualCluster> {
    if logical_clusters.is_empty() {
        return Vec::new();
    }

    let mut full_text = String::new();
    let mut cluster_first_char_idx = Vec::with_capacity(logical_clusters.len());
    let mut char_cursor = 0usize;
    for (txt, _) in logical_clusters {
        cluster_first_char_idx.push(char_cursor);
        let cnt = txt.chars().count().max(1);
        if txt.is_empty() {
            full_text.push(' ');
        } else {
            full_text.push_str(txt);
        }
        char_cursor += cnt;
    }

    let base_dir = match explicit_rtl_para {
        Some(true) => ParagraphDirection::RightToLeft,
        Some(false) => ParagraphDirection::LeftToRight,
        None => ParagraphDirection::Auto,
    };
    let bidi = resolve_paragraph_bidi(&full_text, base_dir);

    let mut levels: Vec<u8> = Vec::with_capacity(logical_clusters.len());
    for &cidx in &cluster_first_char_idx {
        let lvl = bidi.levels.get(cidx).copied().unwrap_or(bidi.base_level);
        levels.push(lvl);
    }

    let mut order: Vec<usize> = (0..logical_clusters.len()).collect();
    let max_lvl = *levels.iter().max().unwrap_or(&0);
    let min_odd = levels
        .iter()
        .copied()
        .filter(|l| l % 2 == 1)
        .min()
        .unwrap_or(1);
    if max_lvl > 0 {
        for lvl in (min_odd..=max_lvl).rev() {
            let mut start = 0usize;
            while start < order.len() {
                if levels[order[start]] >= lvl {
                    let mut end = start + 1;
                    while end < order.len() && levels[order[end]] >= lvl {
                        end += 1;
                    }
                    order[start..end].reverse();
                    start = end;
                } else {
                    start += 1;
                }
            }
        }
    }

    let mut elongations = vec![Twip(0); logical_clusters.len()];
    if let Some(target_w) = target_justify_width {
        let raw_sum: i32 = logical_clusters.iter().map(|(_, w)| w.0.max(0)).sum();
        let deficit = (target_w.0 - raw_sum).max(0);
        if deficit > 0 && kashida_mode != KashidaScale::None {
            let kashida_ratio = match kashida_mode {
                KashidaScale::None => 0.0,
                KashidaScale::Low => 0.35,
                KashidaScale::Medium => 0.65,
                KashidaScale::High => 1.0,
            };
            let kashida_budget = ((deficit as f64) * kashida_ratio).round() as i32;
            let kashida_slots: Vec<usize> = (0..logical_clusters.len())
                .filter(|&i| {
                    shape_arabic_logical_run(&logical_clusters[i].0)
                        .iter()
                        .any(|c| c.kashida_after)
                })
                .collect();
            if !kashida_slots.is_empty() {
                let each = kashida_budget / (kashida_slots.len() as i32);
                let mut rem = kashida_budget - each * (kashida_slots.len() as i32);
                for &slot in &kashida_slots {
                    let extra = if rem > 0 {
                        rem -= 1;
                        1
                    } else {
                        0
                    };
                    elongations[slot] = Twip(each + extra);
                }
            }
        }
    }

    let mut cursor_x = line_left_twip.0;
    let mut out = Vec::with_capacity(order.len());
    for &log_idx in &order {
        let (ref txt, base_w) = logical_clusters[log_idx];
        let k_ext = elongations[log_idx];
        let eff_w = Twip(base_w.0.max(0) + k_ext.0);
        out.push(BidiVisualCluster {
            logical_index: log_idx,
            visual_x_twip: Twip(cursor_x),
            width_twip: eff_w,
            level: levels[log_idx],
            text: txt.clone(),
            kashida_elongation_twip: k_ext,
        });
        cursor_x += eff_w.0;
    }
    out
}

pub fn compute_visual_table_column_x_offsets(
    col_widths: &[Twip],
    table_left_x: Twip,
    bidi_visual_rtl: bool,
) -> Vec<Twip> {
    let mut offsets = vec![Twip(0); col_widths.len()];
    if !bidi_visual_rtl {
        let mut cur = table_left_x.0;
        for (i, w) in col_widths.iter().enumerate() {
            offsets[i] = Twip(cur);
            cur += w.0.max(0);
        }
    } else {
        let total_w: i32 = col_widths.iter().map(|w| w.0.max(0)).sum();
        let mut cur_right = table_left_x.0 + total_w;
        for (i, w) in col_widths.iter().enumerate() {
            cur_right -= w.0.max(0);
            offsets[i] = Twip(cur_right);
        }
    }
    offsets
}
