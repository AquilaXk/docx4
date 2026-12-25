// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RtfControlCategory {
    CharacterFormat,
    ParagraphFormat,
    SectionFormat,
    TableFormat,
    Destination,
    Encoding,
    SpecialChar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RtfControlSpec {
    pub word: &'static str,
    pub category: RtfControlCategory,
    pub takes_param: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RtfResolvedParState {
    pub align: &'static str,
    pub left_indent_twip: i32,
    pub right_indent_twip: i32,
    pub first_line_twip: i32,
    pub space_before_twip: i32,
    pub space_after_twip: i32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub font_size_hps: i32,
    pub ansicpg: u16,
}

pub fn lookup_rtf_control_spec(word: &str) -> Option<RtfControlSpec> {
    let w = word.trim_start_matches('\\');
    Some(match w {
        "b" | "i" | "ul" | "strike" | "scaps" | "super" | "sub" => RtfControlSpec {
            word: "char_flag",
            category: RtfControlCategory::CharacterFormat,
            takes_param: true,
        },
        "fs" | "f" | "cf" | "cb" | "highlight" => RtfControlSpec {
            word: "char_val",
            category: RtfControlCategory::CharacterFormat,
            takes_param: true,
        },
        "pard" | "ql" | "qc" | "qr" | "qj" => RtfControlSpec {
            word: "para_align",
            category: RtfControlCategory::ParagraphFormat,
            takes_param: false,
        },
        "li" | "ri" | "fi" | "sb" | "sa" | "sl" => RtfControlSpec {
            word: "para_metric",
            category: RtfControlCategory::ParagraphFormat,
            takes_param: true,
        },
        "trowd" | "cellx" | "intbl" | "row" | "cell" => RtfControlSpec {
            word: "table_ctrl",
            category: RtfControlCategory::TableFormat,
            takes_param: true,
        },
        "ansicpg" | "uc" | "u" | "fcharset" => RtfControlSpec {
            word: "encoding",
            category: RtfControlCategory::Encoding,
            takes_param: true,
        },
        "fonttbl" | "colortbl" | "stylesheet" | "pict" | "shppict" | "footnote" => RtfControlSpec {
            word: "dest",
            category: RtfControlCategory::Destination,
            takes_param: false,
        },
        "par" | "line" | "tab" | "page" | "sect" => RtfControlSpec {
            word: "special",
            category: RtfControlCategory::SpecialChar,
            takes_param: false,
        },
        _ => return None,
    })
}

pub fn apply_rtf_control(state: &mut RtfResolvedParState, word: &str, param: Option<i32>) {
    match word.trim_start_matches('\\') {
        "pard" => {
            state.align = "left";
            state.left_indent_twip = 0;
            state.right_indent_twip = 0;
            state.first_line_twip = 0;
            state.space_before_twip = 0;
            state.space_after_twip = 0;
        }
        "ql" => state.align = "left",
        "qc" => state.align = "center",
        "qr" => state.align = "right",
        "qj" => state.align = "both",
        "li" => state.left_indent_twip = param.unwrap_or(0),
        "ri" => state.right_indent_twip = param.unwrap_or(0),
        "fi" => state.first_line_twip = param.unwrap_or(0),
        "sb" => state.space_before_twip = param.unwrap_or(0),
        "sa" => state.space_after_twip = param.unwrap_or(0),
        "b" => state.bold = param.unwrap_or(1) != 0,
        "i" => state.italic = param.unwrap_or(1) != 0,
        "ul" => state.underline = param.unwrap_or(1) != 0,
        "ulnone" => state.underline = false,
        "fs" => state.font_size_hps = param.unwrap_or(24).max(2),
        "ansicpg" => state.ansicpg = param.unwrap_or(1252) as u16,
        _ => {}
    }
}

pub fn emit_rtf_par_controls(state: &RtfResolvedParState) -> String {
    let mut s = String::from("\\pard");
    match state.align {
        "center" => s.push_str("\\qc"),
        "right" => s.push_str("\\qr"),
        "both" => s.push_str("\\qj"),
        _ => s.push_str("\\ql"),
    }
    if state.left_indent_twip != 0 {
        s.push_str(&format!("\\li{}", state.left_indent_twip));
    }
    if state.right_indent_twip != 0 {
        s.push_str(&format!("\\ri{}", state.right_indent_twip));
    }
    if state.first_line_twip != 0 {
        s.push_str(&format!("\\fi{}", state.first_line_twip));
    }
    if state.space_before_twip != 0 {
        s.push_str(&format!("\\sb{}", state.space_before_twip));
    }
    if state.space_after_twip != 0 {
        s.push_str(&format!("\\sa{}", state.space_after_twip));
    }
    if state.bold {
        s.push_str("\\b");
    }
    if state.italic {
        s.push_str("\\i");
    }
    if state.underline {
        s.push_str("\\ul");
    }
    if state.font_size_hps > 0 {
        s.push_str(&format!("\\fs{}", state.font_size_hps));
    }
    s
}
