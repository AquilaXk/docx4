// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::ir::{docx_bytes_to_ir, ir_to_docx_bytes, IntermediateDoc, IrBlock, IrCell, RichSpan};
use docx4_docbin::codepage_cjk::decode_codepage_bytes;
use docx4_docbin::codepage_sbcs::decode_sbcs_bytes;
use docx4_model::Justification;

pub fn export_docx_to_rtf_bytes(docx_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_rtf_bytes_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn export_docx_to_rtf_bytes_inner(docx_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ir = docx_bytes_to_ir(docx_bytes)?;
    let mut rtf = String::from(
        "{\\rtf1\\ansi\\ansicpg1252\\uc1\\deff0{\\fonttbl{\\f0\\fswiss Carlito;}{\\f1\\fmodern Courier New;}}{\\colortbl ;\\red0\\green0\\blue0;\\red5\\green99\\blue193;}\n",
    );

    for blk in &ir.blocks {
        match blk {
            IrBlock::Paragraph {
                heading_level,
                align,
                spans,
                ..
            } => {
                rtf.push_str("\\pard");
                match align {
                    Justification::Center => rtf.push_str("\\qc"),
                    Justification::End => rtf.push_str("\\qr"),
                    Justification::Both => rtf.push_str("\\qj"),
                    _ => rtf.push_str("\\ql"),
                }
                if let Some(hl) = heading_level {
                    let fs = match hl {
                        1 => 36,
                        2 => 30,
                        3 => 26,
                        _ => 24,
                    };
                    rtf.push_str(&format!("\\sb240\\sa120\\b\\fs{} ", fs));
                } else {
                    rtf.push_str("\\sa160\\fs22 ");
                }
                emit_rtf_spans(&mut rtf, spans, heading_level.is_some());
                if heading_level.is_some() {
                    rtf.push_str("\\b0");
                }
                rtf.push_str("\\par\n");
            }
            IrBlock::Table { rows, .. } => {
                for r in rows {
                    let n_cols = r.len().max(1);
                    let each_w = 9000 / (n_cols as i32);
                    rtf.push_str("\\trowd\\trgaph108");
                    for ci in 0..n_cols {
                        rtf.push_str(&format!("\\cellx{}", (ci as i32 + 1) * each_w));
                    }
                    rtf.push('\n');
                    for c in r {
                        rtf.push_str("\\pard\\intbl ");
                        for (pi, cp) in c.paragraphs.iter().enumerate() {
                            if pi > 0 {
                                rtf.push_str("\\line ");
                            }
                            emit_rtf_spans(&mut rtf, cp, c.is_header);
                        }
                        rtf.push_str("\\cell\n");
                    }
                    rtf.push_str("\\row\n");
                }
            }
            IrBlock::DisplayMath { expr, .. } => {
                let tex = docx4_omml::format_omml_to_latex(expr);
                rtf.push_str("\\pard\\qc\\i ");
                rtf_escape_str(&mut rtf, &tex);
                rtf.push_str("\\i0\\par\n");
            }
        }
    }

    rtf.push('}');
    Ok(rtf.into_bytes())
}

fn emit_rtf_spans(rtf: &mut String, spans: &[RichSpan], force_bold: bool) {
    for sp in spans {
        rtf.push('{');
        if sp.bold || force_bold {
            rtf.push_str("\\b");
        }
        if sp.italic {
            rtf.push_str("\\i");
        }
        if sp.underline {
            rtf.push_str("\\ul");
        }
        if sp.strike {
            rtf.push_str("\\strike");
        }
        if sp.code {
            rtf.push_str("\\f1");
        }
        if let Some(sz) = sp.size_hps {
            rtf.push_str(&format!("\\fs{}", sz));
        }
        rtf.push(' ');
        rtf_escape_str(rtf, &sp.text);
        if let Some(fn_txt) = &sp.footnote_text {
            rtf.push_str("{\\footnote\\pard\\plain\\fs18 ");
            rtf_escape_str(rtf, fn_txt);
            rtf.push('}');
        }
        rtf.push('}');
    }
}

fn rtf_escape_str(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\t' => out.push_str("\\tab "),
            '\n' => out.push_str("\\line "),
            c if (c as u32) < 0x80 => out.push(c),
            c => {
                let mut u16_buf = [0u16; 2];
                for u in c.encode_utf16(&mut u16_buf) {
                    out.push_str(&format!("\\u{}?", (*u) as i16));
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
struct RtfState {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    fs_hps: Option<i32>,
    uc_skip: usize,
    skip_dest: bool,
    in_footnote: bool,
    in_table: bool,
    align: Justification,
    heading_level: Option<u8>,
}

impl Default for RtfState {
    fn default() -> Self {
        Self {
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            fs_hps: None,
            uc_skip: 1,
            skip_dest: false,
            in_footnote: false,
            in_table: false,
            align: Justification::Start,
            heading_level: None,
        }
    }
}

pub fn import_rtf_bytes_to_docx(rtf_bytes: &[u8]) -> Result<Vec<u8>, crate::FormatError> {
    import_rtf_bytes_to_docx_inner(rtf_bytes).map_err(crate::FormatError::from)
}

fn import_rtf_bytes_to_docx_inner(rtf_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let bytes = rtf_bytes;
    let mut i = 0usize;
    let mut ansicpg: u16 = 1252;
    let mut stack: Vec<RtfState> = Vec::new();
    let mut cur = RtfState::default();

    let mut ir = IntermediateDoc::default();
    let mut cur_spans: Vec<RichSpan> = Vec::new();
    let mut cur_text = String::new();
    let mut fn_buf = String::new();
    let mut pending_hex: Vec<u8> = Vec::new();

    let mut cur_row_cells: Vec<IrCell> = Vec::new();
    let mut cur_cell_paras: Vec<Vec<RichSpan>> = Vec::new();
    let mut table_rows: Vec<Vec<IrCell>> = Vec::new();

    let flush_hex = |hex_buf: &mut Vec<u8>, cpg: u16, dst: &mut String| {
        if hex_buf.is_empty() {
            return;
        }
        let decoded = if matches!(cpg, 932 | 936 | 949 | 950) {
            decode_codepage_bytes(hex_buf, cpg)
        } else {
            decode_sbcs_bytes(hex_buf, cpg)
        };
        dst.push_str(&decoded);
        hex_buf.clear();
    };

    let flush_span = |txt: &mut String, st: &RtfState, spans: &mut Vec<RichSpan>| {
        if !txt.is_empty() {
            spans.push(RichSpan {
                text: std::mem::take(txt),
                bold: st.bold,
                italic: st.italic,
                underline: st.underline,
                strike: st.strike,
                size_hps: st.fs_hps,
                ..RichSpan::default()
            });
        }
    };

    let flush_table = |trows: &mut Vec<Vec<IrCell>>, doc_ir: &mut IntermediateDoc| {
        if !trows.is_empty() {
            doc_ir.blocks.push(IrBlock::Table {
                col_widths_twip: Vec::new(),
                rows: std::mem::take(trows),
                header_rows: 0,
                source_lines: None,
            });
        }
    };

    let mut pending_high_surrogate: Option<u16> = None;

    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'{' => {
                if !cur.skip_dest {
                    let tgt = if cur.in_footnote {
                        &mut fn_buf
                    } else {
                        &mut cur_text
                    };
                    flush_hex(&mut pending_hex, ansicpg, tgt);
                    if !cur.in_footnote {
                        flush_span(&mut cur_text, &cur, &mut cur_spans);
                    }
                }
                stack.push(cur.clone());
                i += 1;
                if i + 1 < bytes.len() && bytes[i] == b'\\' && bytes[i + 1] == b'*' {
                    cur.skip_dest = true;
                    i += 2;
                }
            }
            b'}' => {
                let was_footnote = cur.in_footnote && !cur.skip_dest;
                if !cur.skip_dest {
                    let tgt = if cur.in_footnote {
                        &mut fn_buf
                    } else {
                        &mut cur_text
                    };
                    flush_hex(&mut pending_hex, ansicpg, tgt);
                    if !cur.in_footnote {
                        flush_span(&mut cur_text, &cur, &mut cur_spans);
                    }
                }
                if let Some(prev) = stack.pop() {
                    cur = prev;
                }
                if was_footnote && !cur.in_footnote && !fn_buf.is_empty() {
                    cur_spans.push(RichSpan {
                        footnote_text: Some(std::mem::take(&mut fn_buf)),
                        ..RichSpan::default()
                    });
                }
                i += 1;
            }
            b'\r' | b'\n' => {
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= bytes.len() {
                    break;
                }
                let next = bytes[i];
                if next == b'\'' && i + 2 < bytes.len() {
                    let h_str = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("20");
                    if let Ok(hv) = u8::from_str_radix(h_str, 16) {
                        if !cur.skip_dest {
                            pending_hex.push(hv);
                        }
                    }
                    i += 3;
                    continue;
                }
                if matches!(next, b'\\' | b'{' | b'}') {
                    if !cur.skip_dest {
                        let tgt = if cur.in_footnote {
                            &mut fn_buf
                        } else {
                            &mut cur_text
                        };
                        flush_hex(&mut pending_hex, ansicpg, tgt);
                        tgt.push(next as char);
                    }
                    i += 1;
                    continue;
                }
                if next == b'~' {
                    if !cur.skip_dest {
                        let tgt = if cur.in_footnote {
                            &mut fn_buf
                        } else {
                            &mut cur_text
                        };
                        flush_hex(&mut pending_hex, ansicpg, tgt);
                        tgt.push('\u{00A0}');
                    }
                    i += 1;
                    continue;
                }

                let start_kw = i;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let kw = std::str::from_utf8(&bytes[start_kw..i]).unwrap_or("");
                let mut sign = 1i32;
                if i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'+') {
                    if bytes[i] == b'-' {
                        sign = -1;
                    }
                    i += 1;
                }
                let start_num = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let param: Option<i32> = if i > start_num {
                    std::str::from_utf8(&bytes[start_num..i])
                        .ok()
                        .and_then(|s| s.parse::<i32>().ok())
                        .map(|v| v * sign)
                } else {
                    None
                };
                if i < bytes.len() && bytes[i] == b' ' {
                    i += 1;
                }

                if matches!(
                    kw,
                    "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "header" | "footer"
                ) {
                    cur.skip_dest = true;
                    continue;
                }
                if cur.skip_dest {
                    continue;
                }

                if kw != "u" {
                    let tgt = if cur.in_footnote {
                        &mut fn_buf
                    } else {
                        &mut cur_text
                    };
                    flush_hex(&mut pending_hex, ansicpg, tgt);
                }

                match kw {
                    "ansicpg" => {
                        if let Some(cp) = param {
                            if cp > 0 {
                                ansicpg = cp as u16;
                            }
                        }
                    }
                    "uc" => {
                        cur.uc_skip = param.unwrap_or(1).max(0) as usize;
                    }
                    "u" => {
                        let tgt = if cur.in_footnote {
                            &mut fn_buf
                        } else {
                            &mut cur_text
                        };
                        flush_hex(&mut pending_hex, ansicpg, tgt);
                        if let Some(p) = param {
                            let code16 = (p as i16) as u16;
                            if (0xD800..=0xDBFF).contains(&code16) {
                                pending_high_surrogate = Some(code16);
                            } else if (0xDC00..=0xDFFF).contains(&code16) {
                                if let Some(hi) = pending_high_surrogate.take() {
                                    let cp32 = 0x10000
                                        + (((hi - 0xD800) as u32) << 10)
                                        + ((code16 - 0xDC00) as u32);
                                    if let Some(ch) = char::from_u32(cp32) {
                                        tgt.push(ch);
                                    }
                                }
                            } else if let Some(ch) = char::from_u32(code16 as u32) {
                                tgt.push(ch);
                            }
                        }
                        let mut skipped = 0usize;
                        while skipped < cur.uc_skip && i < bytes.len() {
                            if bytes[i] == b'\\' && i + 3 < bytes.len() && bytes[i + 1] == b'\'' {
                                i += 4;
                            } else {
                                i += 1;
                            }
                            skipped += 1;
                        }
                    }
                    "footnote" => {
                        flush_span(&mut cur_text, &cur, &mut cur_spans);
                        cur.in_footnote = true;
                    }
                    "pard" => {
                        flush_span(&mut cur_text, &cur, &mut cur_spans);
                        cur.align = Justification::Start;
                        cur.heading_level = None;
                        cur.in_table = false;
                    }
                    "intbl" => {
                        cur.in_table = true;
                    }
                    "ql" => cur.align = Justification::Start,
                    "qc" => cur.align = Justification::Center,
                    "qr" => cur.align = Justification::End,
                    "qj" => cur.align = Justification::Both,
                    "b" => {
                        flush_span(&mut cur_text, &cur, &mut cur_spans);
                        cur.bold = param != Some(0);
                    }
                    "i" => {
                        flush_span(&mut cur_text, &cur, &mut cur_spans);
                        cur.italic = param != Some(0);
                    }
                    "ul" => {
                        flush_span(&mut cur_text, &cur, &mut cur_spans);
                        cur.underline = param != Some(0);
                    }
                    "ulnone" => {
                        flush_span(&mut cur_text, &cur, &mut cur_spans);
                        cur.underline = false;
                    }
                    "strike" => {
                        flush_span(&mut cur_text, &cur, &mut cur_spans);
                        cur.strike = param != Some(0);
                    }
                    "plain" => {
                        flush_span(&mut cur_text, &cur, &mut cur_spans);
                        cur.bold = false;
                        cur.italic = false;
                        cur.underline = false;
                        cur.strike = false;
                    }
                    "fs" => {
                        flush_span(&mut cur_text, &cur, &mut cur_spans);
                        cur.fs_hps = param;
                        if let Some(sz) = param {
                            if cur.bold && sz >= 30 {
                                cur.heading_level = Some(if sz >= 36 { 1 } else { 2 });
                            }
                        }
                    }
                    "tab" => {
                        let tgt = if cur.in_footnote {
                            &mut fn_buf
                        } else {
                            &mut cur_text
                        };
                        tgt.push('\t');
                    }
                    "line" => {
                        let tgt = if cur.in_footnote {
                            &mut fn_buf
                        } else {
                            &mut cur_text
                        };
                        tgt.push('\n');
                    }
                    "par" => {
                        if cur.in_footnote {
                            fn_buf.push('\n');
                        } else if cur.in_table {
                            flush_span(&mut cur_text, &cur, &mut cur_spans);
                            cur_cell_paras.push(std::mem::take(&mut cur_spans));
                        } else {
                            flush_table(&mut table_rows, &mut ir);
                            flush_span(&mut cur_text, &cur, &mut cur_spans);
                            ir.blocks.push(IrBlock::Paragraph {
                                heading_level: cur.heading_level,
                                list_ordered: None,
                                list_level: 0,
                                blockquote: false,
                                code_block_lang: None,
                                align: cur.align,
                                spans: std::mem::take(&mut cur_spans),
                                source_lines: None,
                            });
                        }
                    }
                    "cell" => {
                        flush_span(&mut cur_text, &cur, &mut cur_spans);
                        if !cur_spans.is_empty() || cur_cell_paras.is_empty() {
                            cur_cell_paras.push(std::mem::take(&mut cur_spans));
                        }
                        cur_row_cells.push(IrCell {
                            col_span: 1,
                            is_header: false,
                            paragraphs: std::mem::take(&mut cur_cell_paras),
                        });
                    }
                    "row" if !cur_row_cells.is_empty() => {
                        table_rows.push(std::mem::take(&mut cur_row_cells));
                    }
                    _ => {}
                }
            }
            other => {
                if !cur.skip_dest {
                    let tgt = if cur.in_footnote {
                        &mut fn_buf
                    } else {
                        &mut cur_text
                    };
                    flush_hex(&mut pending_hex, ansicpg, tgt);
                    tgt.push(other as char);
                }
                i += 1;
            }
        }
    }

    flush_table(&mut table_rows, &mut ir);
    if !cur_text.is_empty() || !cur_spans.is_empty() {
        flush_span(&mut cur_text, &cur, &mut cur_spans);
        ir.blocks.push(IrBlock::Paragraph {
            heading_level: cur.heading_level,
            list_ordered: None,
            list_level: 0,
            blockquote: false,
            code_block_lang: None,
            align: cur.align,
            spans: cur_spans,
            source_lines: None,
        });
    }

    ir_to_docx_bytes(&ir).map_err(String::from)
}
