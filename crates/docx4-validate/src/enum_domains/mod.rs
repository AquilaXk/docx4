// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{ValidationReport, WordConformanceTier};
use docx4_xml::XmlElement;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumAuditResult {
    pub checked: usize,
    pub transitional_aliases: usize,
    pub invalid_values: Vec<(String, String, String)>,
}

pub mod drawing_math;
pub mod wordml;

pub use drawing_math::{
    validate_anchor_rel_from_h_value, validate_anchor_rel_from_v_value,
    validate_chart_bar_direction_value, validate_chart_grouping_kind_value,
    validate_chart_legend_side_value, validate_doc_protect_edit_mode_value,
    validate_drawing_arrow_kind_value, validate_drawing_dash_preset_value,
    validate_drop_cap_mode_value, validate_field_char_kind_value,
    validate_header_footer_slot_value, validate_level_suffix_kind_value,
    validate_math_fraction_kind_value, validate_math_justification_value,
    validate_math_script_kind_value, validate_math_style_kind_value,
    validate_multi_level_kind_value, validate_note_placement_kind_value,
    validate_note_special_kind_value, validate_number_format_kind_value,
    validate_ruby_align_mode_value, validate_sdt_lock_mode_value, validate_wrap_text_side_value,
    AnchorRelFromH, AnchorRelFromV, ChartBarDirection, ChartGroupingKind, ChartLegendSide,
    DocProtectEditMode, DrawingArrowKind, DrawingDashPreset, DropCapMode, FieldCharKind,
    HeaderFooterSlot, LevelSuffixKind, MathFractionKind, MathJustification, MathScriptKind,
    MathStyleKind, MultiLevelKind, NotePlacementKind, NoteSpecialKind, NumberFormatKind,
    RubyAlignMode, SdtLockMode, WrapTextSide,
};
pub use wordml::{
    validate_border_line_style_value, validate_break_clear_side_value, validate_break_kind_value,
    validate_emphasis_mark_kind_value, validate_highlight_color_name_value,
    validate_line_spacing_rule_value, validate_merge_cell_mode_value,
    validate_page_orient_kind_value, validate_paragraph_align_value,
    validate_run_vertical_align_value, validate_section_start_kind_value,
    validate_shading_pattern_value, validate_style_category_value, validate_tab_leader_kind_value,
    validate_tab_stop_kind_value, validate_table_layout_mode_value,
    validate_table_width_unit_value, validate_text_flow_direction_value,
    validate_theme_color_slot_value, validate_underline_pattern_value,
    validate_vertical_justify_value, BorderLineStyle, BreakClearSide, BreakKind, EmphasisMarkKind,
    HighlightColorName, LineSpacingRule, MergeCellMode, PageOrientKind, ParagraphAlign,
    RunVerticalAlign, SectionStartKind, ShadingPattern, StyleCategory, TabLeaderKind, TabStopKind,
    TableLayoutMode, TableWidthUnit, TextFlowDirection, ThemeColorSlot, UnderlinePattern,
    VerticalJustify,
};

pub fn audit_tree_enumerations(
    root: &XmlElement,
    part_name: &str,
    strict_conformance: bool,
    emit_warnings: bool,
    rep: &mut ValidationReport,
) -> EnumAuditResult {
    let mut res = EnumAuditResult {
        checked: 0,
        transitional_aliases: 0,
        invalid_values: Vec::new(),
    };
    walk_enums(
        root,
        part_name,
        strict_conformance,
        emit_warnings,
        &mut res,
        rep,
    );
    res
}

fn walk_enums(
    el: &XmlElement,
    part_name: &str,
    strict_conformance: bool,
    emit_warnings: bool,
    res: &mut EnumAuditResult,
    rep: &mut ValidationReport,
) {
    let pfx = el.qname.split_once(':').map(|x| x.0).unwrap_or("");
    let local = el.local_name();

    for (ak, av) in &el.attrs {
        if ak == "xmlns" || ak.starts_with("xmlns:") {
            continue;
        }
        let al = ak.split_once(':').map(|x| x.1).unwrap_or(ak.as_str());
        let outcome = dispatch_enum_check(pfx, local, al, av);
        if let Some(chk) = outcome {
            res.checked += 1;
            match chk {
                Ok((canonical, is_alias)) => {
                    if is_alias {
                        res.transitional_aliases += 1;
                        if strict_conformance && emit_warnings {
                            rep.push(
                                "ENUM_TRANSITIONAL_ALIAS_IN_STRICT",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!(
                                    "<{}> @{}='{}' uses Transitional token; Strict expects '{}'",
                                    el.qname, ak, av, canonical
                                ),
                            );
                        }
                    }
                }
                Err(msg) => {
                    res.invalid_values
                        .push((el.qname.clone(), ak.clone(), av.clone()));
                    if emit_warnings {
                        rep.push(
                            "ENUM_DOMAIN_INVALID",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("<{}> @{}='{}': {}", el.qname, ak, av, msg),
                        );
                    }
                }
            }
        }
    }

    for ch in el.child_elements() {
        walk_enums(ch, part_name, strict_conformance, emit_warnings, res, rep);
    }
}

fn dispatch_enum_check(
    pfx: &str,
    local: &str,
    attr_local: &str,
    val: &str,
) -> Option<Result<(&'static str, bool), &'static str>> {
    match (pfx, local, attr_local) {
        ("w" | "", "jc", "val") => Some(validate_paragraph_align_value(val)),
        ("w" | "", "lvlJc", "val") => Some(validate_paragraph_align_value(val)),
        (
            "w" | "",
            "top" | "left" | "bottom" | "right" | "insideH" | "insideV" | "between" | "bar"
            | "tl2br" | "tr2bl",
            "val",
        ) => Some(validate_border_line_style_value(val)),
        ("w" | "", "shd", "val") => Some(validate_shading_pattern_value(val)),
        ("w" | "", "tab", "val") => Some(validate_tab_stop_kind_value(val)),
        ("w" | "", "tab", "leader") => Some(validate_tab_leader_kind_value(val)),
        ("w" | "", "spacing", "lineRule") => Some(validate_line_spacing_rule_value(val)),
        ("w" | "", "br", "type") => Some(validate_break_kind_value(val)),
        ("w" | "", "br", "clear") => Some(validate_break_clear_side_value(val)),
        ("w" | "", "type", "val") if pfx == "w" => None,
        ("w" | "", "pgSz", "orient") => Some(validate_page_orient_kind_value(val)),
        ("w" | "", "textDirection", "val") => Some(validate_text_flow_direction_value(val)),
        ("w" | "", "vAlign", "val") => Some(validate_vertical_justify_value(val)),
        ("w" | "", "tblLayout", "type") => Some(validate_table_layout_mode_value(val)),
        ("w" | "", "tcW" | "tblW" | "tblInd" | "tblCellSpacing" | "wBefore" | "wAfter", "type") => {
            Some(validate_table_width_unit_value(val))
        }
        ("w" | "", "vMerge" | "hMerge", "val") => Some(validate_merge_cell_mode_value(val)),
        ("w" | "", "u", "val") => Some(validate_underline_pattern_value(val)),
        ("w" | "", "em", "val") => Some(validate_emphasis_mark_kind_value(val)),
        ("w" | "", "vertAlign", "val") => Some(validate_run_vertical_align_value(val)),
        ("w" | "", "highlight", "val") => Some(validate_highlight_color_name_value(val)),
        ("w" | "", "color" | "u", "themeColor") => Some(validate_theme_color_slot_value(val)),
        ("w" | "", "shd", "themeFill" | "themeColor") => Some(validate_theme_color_slot_value(val)),
        ("w" | "", "style", "type") => Some(validate_style_category_value(val)),
        ("w" | "", "numFmt", "val") => Some(validate_number_format_kind_value(val)),
        ("w" | "", "suff", "val") => Some(validate_level_suffix_kind_value(val)),
        ("w" | "", "multiLevelType", "val") => Some(validate_multi_level_kind_value(val)),
        ("w" | "", "fldChar", "fldCharType") => Some(validate_field_char_kind_value(val)),
        ("w" | "", "lock", "val") => Some(validate_sdt_lock_mode_value(val)),
        ("w" | "", "headerReference" | "footerReference", "type") => {
            Some(validate_header_footer_slot_value(val))
        }
        ("w" | "", "pos", "val") => None,
        ("w" | "", "footnote" | "endnote", "type") => Some(validate_note_special_kind_value(val)),
        ("w" | "", "rubyAlign", "val") => Some(validate_ruby_align_mode_value(val)),
        ("w" | "", "framePr", "dropCap") => Some(validate_drop_cap_mode_value(val)),
        ("w" | "", "documentProtection", "edit") => Some(validate_doc_protect_edit_mode_value(val)),
        ("wp", "wrapSquare" | "wrapTight" | "wrapThrough", "wrapText") => {
            Some(validate_wrap_text_side_value(val))
        }
        ("wp", "positionH", "relativeFrom") => Some(validate_anchor_rel_from_h_value(val)),
        ("wp", "positionV", "relativeFrom") => Some(validate_anchor_rel_from_v_value(val)),
        ("a", "prstDash", "val") => Some(validate_drawing_dash_preset_value(val)),
        ("a", "headEnd" | "tailEnd", "type") => Some(validate_drawing_arrow_kind_value(val)),
        ("c", "grouping", "val") => Some(validate_chart_grouping_kind_value(val)),
        ("c", "barDir", "val") => Some(validate_chart_bar_direction_value(val)),
        ("c", "legendPos", "val") => Some(validate_chart_legend_side_value(val)),
        ("m", "jc", "val") => Some(validate_math_justification_value(val)),
        ("m", "sty", "val") => Some(validate_math_style_kind_value(val)),
        ("m", "scr", "val") => Some(validate_math_script_kind_value(val)),
        _ => None,
    }
}
