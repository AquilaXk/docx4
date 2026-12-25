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

pub(crate) fn lookup_rtf_control_spec(word: &str) -> Option<RtfControlSpec> {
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
