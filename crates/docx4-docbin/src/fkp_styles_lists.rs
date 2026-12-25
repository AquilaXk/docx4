// SPDX-License-Identifier: MIT OR Apache-2.0
//! `[MS-DOC]` `ChpxFkp` & `PapxFkp` 512-byte Formatted Disk Page decoders ([MS-DOC] 97-2003 & [MS-DOC] legacy 6/95),
//! `SttbfFfn` font table, `Stsh` stylesheet inheritance resolver, and `PlcfLst`/`PlfLfo`/`LfoLvl` list tables.

use crate::fib::WordFib;
use crate::sprm::{DocChpProps, DocPapProps};
use crate::word95_dop::transcode_word95_grpprl_to_word97;

const MAX_FKP_PAGES: usize = 65_536;
const MAX_STYLES: usize = 4_096;
const MAX_FONTS: usize = 4_096;
const MAX_LISTS: usize = 2_048;

/// Character formatting run mapped to a `[fc_start, fc_end)` byte range in `WordDocument`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FcChpRun {
    pub fc_start: u32,
    pub fc_end: u32,
    pub grpprl: Vec<u8>,
}

/// Paragraph formatting run mapped to a `[fc_start, fc_end)` byte range in `WordDocument`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FcPapRun {
    pub fc_start: u32,
    pub fc_end: u32,
    pub istd: u16,
    pub grpprl: Vec<u8>,
}

/// Decoded stylesheet entry from `[MS-DOC]` `STSH`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocStyleEntry {
    pub istd: u16,
    pub name: String,
    pub wml_style_id: String,
    pub is_paragraph_style: bool,
    pub base_istd: Option<u16>,
    pub pap_grpprl: Vec<u8>,
    pub chp_grpprl: Vec<u8>,
}

/// Single level definition within a multi-level list (`LVL` / `LVLF`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocListLevel {
    pub start_at: i32,
    pub nfc: u8,
    pub text_pattern: String,
    pub suffix: &'static str,
    pub dxa_left: i32,
    pub dxa_hanging: i32,
}

/// List format override entry combining `PlfLst` and `PlfLfo` (`LFO` + `LFOLVL`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocListOverride {
    pub ilfo: u16,
    pub lsid: i32,
    pub levels: Vec<DocListLevel>,
}

fn r_u16(b: &[u8], off: usize) -> Option<u16> {
    if off + 2 <= b.len() {
        Some(u16::from_le_bytes([b[off], b[off + 1]]))
    } else {
        None
    }
}

fn r_u32(b: &[u8], off: usize) -> Option<u32> {
    if off + 4 <= b.len() {
        Some(u32::from_le_bytes([
            b[off],
            b[off + 1],
            b[off + 2],
            b[off + 3],
        ]))
    } else {
        None
    }
}

/// Maps `[MS-DOC]` list `nfc` number format code to WordprocessingML `<w:numFmt w:val="..."/>`.
pub fn nfc_to_wml_num_fmt(nfc: u8) -> &'static str {
    match nfc {
        0 => "decimal",
        1 => "upperRoman",
        2 => "lowerRoman",
        3 => "upperLetter",
        4 => "lowerLetter",
        5 => "ordinal",
        6 => "cardinalText",
        7 => "ordinalText",
        8 => "hex",
        9 => "chicago",
        10 => "ideographDigital",
        11 => "japaneseCounting",
        12 => "aiueo",
        13 => "iroha",
        14 => "decimalFullWidth",
        18 => "decimalEnclosedCircle",
        22 => "decimalZero",
        23 => "bullet",
        24 => "ganada",
        25 => "chosung",
        30 => "koreanCounting",
        33 => "chineseCounting",
        37 => "ideographTraditional",
        38 => "ideographZodiac",
        41 => "koreanDigital",
        42 => "koreanDigital2",
        43 => "koreanLegal",
        255 => "none",
        _ => "decimal",
    }
}

/// Decodes all `ChpxFkp` 512-byte pages referenced by `PlcfBteChpx`.
pub(crate) fn parse_chpx_fkps(
    word_doc: &[u8],
    table_stream: &[u8],
    fib: &WordFib,
) -> Vec<FcChpRun> {
    let mut out = Vec::new();
    let is_w95 = fib.is_word6_or_95();
    let src = if is_w95 { word_doc } else { table_stream };
    let bte_size = if is_w95 { 2usize } else { 4usize };
    let stride = 4 + bte_size;
    let plc = match fib.fc_lcb.plcfbte_chpx.slice(src) {
        Some(s) if s.len() >= 4 + stride && (s.len() - 4) % stride == 0 => s,
        _ => return out,
    };
    let n = ((plc.len() - 4) / stride).min(MAX_FKP_PAGES);
    let pn_base = (n + 1) * 4;
    for i in 0..n {
        let pn = if is_w95 {
            r_u16(plc, pn_base + i * 2).map(|v| v as usize)
        } else {
            r_u32(plc, pn_base + i * 4).map(|v| (v & 0x003F_FFFF) as usize)
        };
        let Some(page_idx) = pn else { continue };
        let page_off = page_idx.saturating_mul(512);
        if page_off + 512 > word_doc.len() {
            continue;
        }
        decode_chpx_fkp_page(&word_doc[page_off..page_off + 512], is_w95, &mut out);
    }
    out.sort_by_key(|r| r.fc_start);
    out
}

fn decode_chpx_fkp_page(fkp: &[u8], is_w95: bool, out: &mut Vec<FcChpRun>) {
    let crun = fkp[511] as usize;
    if crun == 0 || (crun + 1) * 4 + crun > 511 {
        return;
    }
    let rgb_base = (crun + 1) * 4;
    for r in 0..crun {
        let fc0 = r_u32(fkp, r * 4).unwrap_or(0);
        let fc1 = r_u32(fkp, (r + 1) * 4).unwrap_or(0);
        if fc1 <= fc0 {
            continue;
        }
        let word_off = (fkp[rgb_base + r] as usize) * 2;
        let grpprl = if word_off == 0 || word_off >= 511 {
            Vec::new()
        } else {
            let cb = fkp[word_off] as usize;
            let end = (word_off + 1 + cb).min(511);
            let raw = &fkp[word_off + 1..end];
            if is_w95 {
                transcode_word95_grpprl_to_word97(raw)
            } else {
                raw.to_vec()
            }
        };
        out.push(FcChpRun {
            fc_start: fc0,
            fc_end: fc1,
            grpprl,
        });
    }
}

/// Decodes all `PapxFkp` 512-byte pages referenced by `PlcfBtePapx`.
pub(crate) fn parse_papx_fkps(
    word_doc: &[u8],
    table_stream: &[u8],
    fib: &WordFib,
) -> Vec<FcPapRun> {
    let mut out = Vec::new();
    let is_w95 = fib.is_word6_or_95();
    let src = if is_w95 { word_doc } else { table_stream };
    let bte_size = if is_w95 { 2usize } else { 4usize };
    let stride = 4 + bte_size;
    let plc = match fib.fc_lcb.plcfbte_papx.slice(src) {
        Some(s) if s.len() >= 4 + stride && (s.len() - 4) % stride == 0 => s,
        _ => return out,
    };
    let bx_size = if is_w95 { 7usize } else { 13usize };
    let n = ((plc.len() - 4) / stride).min(MAX_FKP_PAGES);
    let pn_base = (n + 1) * 4;
    for i in 0..n {
        let pn = if is_w95 {
            r_u16(plc, pn_base + i * 2).map(|v| v as usize)
        } else {
            r_u32(plc, pn_base + i * 4).map(|v| (v & 0x003F_FFFF) as usize)
        };
        let Some(page_idx) = pn else { continue };
        let page_off = page_idx.saturating_mul(512);
        if page_off + 512 > word_doc.len() {
            continue;
        }
        decode_papx_fkp_page(
            &word_doc[page_off..page_off + 512],
            bx_size,
            is_w95,
            &mut out,
        );
    }
    out.sort_by_key(|r| r.fc_start);
    out
}

fn decode_papx_fkp_page(fkp: &[u8], bx_size: usize, is_w95: bool, out: &mut Vec<FcPapRun>) {
    let crun = fkp[511] as usize;
    if crun == 0 || (crun + 1) * 4 + crun * bx_size > 511 {
        return;
    }
    let bx_base = (crun + 1) * 4;
    for r in 0..crun {
        let fc0 = r_u32(fkp, r * 4).unwrap_or(0);
        let fc1 = r_u32(fkp, (r + 1) * 4).unwrap_or(0);
        if fc1 <= fc0 {
            continue;
        }
        let word_off = (fkp[bx_base + r * bx_size] as usize) * 2;
        if word_off == 0 || word_off + 3 > 511 {
            out.push(FcPapRun {
                fc_start: fc0,
                fc_end: fc1,
                istd: 0,
                grpprl: Vec::new(),
            });
            continue;
        }
        let cw = fkp[word_off] as usize;
        let (data_start, byte_len) = if cw == 0 && word_off + 2 <= 511 {
            let cw2 = fkp[word_off + 1] as usize;
            (word_off + 2, cw2 * 2)
        } else {
            (word_off + 1, cw.saturating_mul(2).saturating_sub(1))
        };
        let data_end = (data_start + byte_len).min(511);
        if data_start + 2 <= data_end {
            let istd = u16::from_le_bytes([fkp[data_start], fkp[data_start + 1]]);
            let raw_grp = &fkp[data_start + 2..data_end];
            let grpprl = if is_w95 {
                transcode_word95_grpprl_to_word97(raw_grp)
            } else {
                raw_grp.to_vec()
            };
            out.push(FcPapRun {
                fc_start: fc0,
                fc_end: fc1,
                istd,
                grpprl,
            });
        }
    }
}

/// Parses `SttbfFfn` font table supporting both [MS-DOC] 97-2003 (UTF-16LE `FFN`) and [MS-DOC] legacy 6/95 (ANSI `FFN`).
pub(crate) fn parse_sttbf_ffn(table_stream: &[u8], fib: &WordFib) -> Vec<String> {
    let mut fonts = Vec::new();
    let s = match fib.fc_lcb.sttbf_ffn.slice(table_stream) {
        Some(v) if v.len() >= 4 => v,
        _ => return fonts,
    };
    let is_w95 = fib.is_word6_or_95();
    let (count, mut pos) = if r_u16(s, 0) == Some(0xFFFF) && s.len() >= 6 {
        (r_u16(s, 2).unwrap_or(0) as usize, 6usize)
    } else if !is_w95 {
        (r_u16(s, 0).unwrap_or(0) as usize, 4usize)
    } else {
        (r_u16(s, 0).unwrap_or(0) as usize, 2usize)
    };

    for _ in 0..count.min(MAX_FONTS) {
        if pos >= s.len() {
            break;
        }
        let cb_ffn_m1 = s[pos] as usize;
        let rec_len = cb_ffn_m1 + 1;
        if pos + rec_len > s.len() || rec_len < 40 {
            break;
        }
        let rec = &s[pos..pos + rec_len];
        pos += rec_len;
        let name_bytes = &rec[40..];
        let name = if !is_w95 {
            decode_ffn_utf16_name(name_bytes)
        } else {
            let end = name_bytes
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(name_bytes.len());
            String::from_utf8_lossy(&name_bytes[..end]).into_owned()
        };
        fonts.push(if name.trim().is_empty() {
            "Calibri".to_string()
        } else {
            name.trim().to_string()
        });
    }
    fonts
}

fn decode_ffn_utf16_name(name_bytes: &[u8]) -> String {
    let mut u16s = Vec::with_capacity(32);
    let mut k = 0usize;
    while k + 1 < name_bytes.len() {
        let ch = u16::from_le_bytes([name_bytes[k], name_bytes[k + 1]]);
        if ch == 0 {
            break;
        }
        u16s.push(ch);
        k += 2;
    }
    String::from_utf16_lossy(&u16s)
}

/// Maps a built-in `[MS-DOC]` style invariant identifier (`sti`) to a canonical WordprocessingML styleId.
pub fn sti_to_wml_style_id(sti: u16, fallback_name: &str) -> String {
    match sti {
        0 => "Normal".to_string(),
        1..=9 => format!("Heading{}", sti),
        19..=27 => format!("TOC{}", sti - 18),
        29 => "FootnoteText".to_string(),
        30 => "CommentText".to_string(),
        31 => "Header".to_string(),
        32 => "Footer".to_string(),
        34 => "Caption".to_string(),
        43 => "EndnoteText".to_string(),
        62 => "Title".to_string(),
        65 => "DefaultParagraphFont".to_string(),
        74 => "Subtitle".to_string(),
        85 => "Hyperlink".to_string(),
        86 => "FollowedHyperlink".to_string(),
        180 => "ListParagraph".to_string(),
        181 => "Quote".to_string(),
        _ => {
            let cleaned: String = fallback_name
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect();
            if cleaned.is_empty() {
                format!("Style{}", sti)
            } else {
                cleaned
            }
        }
    }
}

/// Extracts the `[MS-DOC]` `STSHI` default ASCII font index (`ftcAsci` at offset 14 of `STSH`).
pub(crate) fn parse_stshi_default_font_idx(table_stream: &[u8], fib: &WordFib) -> Option<u16> {
    let s = fib.fc_lcb.stshf.slice(table_stream)?;
    if s.len() < 16 {
        return None;
    }
    let cb_stshi = r_u16(s, 0)? as usize;
    if cb_stshi < 14 || 2 + cb_stshi > s.len() {
        return None;
    }
    r_u16(s, 14)
}

/// Parses the `[MS-DOC]` `STSH` stylesheet including paragraph, character, and table styles.
pub(crate) fn parse_stsh_styles(table_stream: &[u8], fib: &WordFib) -> Vec<DocStyleEntry> {
    let mut styles = Vec::new();
    let s = match fib.fc_lcb.stshf.slice(table_stream) {
        Some(v) if v.len() >= 16 => v,
        _ => return styles,
    };
    let cb_stshi = r_u16(s, 0).unwrap_or(0) as usize;
    if 2 + cb_stshi > s.len() || cb_stshi < 4 {
        return styles;
    }
    let cstd = (r_u16(s, 2).unwrap_or(0) as usize).min(MAX_STYLES);
    let cb_stdbase_in_file = r_u16(s, 4).unwrap_or(10) as usize;
    let mut pos = 2 + cb_stshi;
    let is_w95 = fib.is_word6_or_95();

    for istd in 0..cstd {
        if pos + 2 > s.len() {
            break;
        }
        let cb_std = r_u16(s, pos).unwrap_or(0) as usize;
        pos += 2;
        if cb_std == 0 {
            continue;
        }
        if pos + cb_std > s.len() || cb_std < cb_stdbase_in_file.max(8) {
            pos = pos.saturating_add(cb_std);
            continue;
        }
        let std_buf = &s[pos..pos + cb_std];
        pos += cb_std;
        if let Some(entry) = parse_single_std(std_buf, istd as u16, cb_stdbase_in_file, is_w95) {
            styles.push(entry);
        }
    }
    styles
}

fn parse_single_std(
    std_buf: &[u8],
    istd: u16,
    cb_stdbase_in_file: usize,
    is_w95: bool,
) -> Option<DocStyleEntry> {
    let w0 = r_u16(std_buf, 0)?;
    let sti = w0 & 0x0FFF;
    let w1 = r_u16(std_buf, 2)?;
    let stk = w1 & 0x000F;
    let istd_base_raw = w1 >> 4;
    let base_istd = if istd_base_raw == 0x0FFF {
        None
    } else {
        Some(istd_base_raw)
    };
    let w2 = r_u16(std_buf, 4)?;
    let cupx = (w2 & 0x000F) as usize;

    let (name, mut u_pos) = read_std_name(std_buf, cb_stdbase_in_file, istd, is_w95);
    let mut pap_grpprl = Vec::new();
    let mut chp_grpprl = Vec::new();
    for u_idx in 0..cupx {
        if u_pos + 2 > std_buf.len() {
            break;
        }
        let cb_upx = r_u16(std_buf, u_pos).unwrap_or(0) as usize;
        u_pos += 2;
        if u_pos + cb_upx > std_buf.len() {
            break;
        }
        let upx = &std_buf[u_pos..u_pos + cb_upx];
        u_pos += cb_upx + (cb_upx & 1);
        if stk == 1 {
            if u_idx == 0 && upx.len() >= 2 {
                pap_grpprl = if is_w95 {
                    transcode_word95_grpprl_to_word97(&upx[2..])
                } else {
                    upx[2..].to_vec()
                };
            } else if u_idx == 1 {
                chp_grpprl = if is_w95 {
                    transcode_word95_grpprl_to_word97(upx)
                } else {
                    upx.to_vec()
                };
            }
        } else if stk == 2 && u_idx == 0 {
            chp_grpprl = if is_w95 {
                transcode_word95_grpprl_to_word97(upx)
            } else {
                upx.to_vec()
            };
        }
    }

    let wml_style_id = sti_to_wml_style_id(sti, &name);
    Some(DocStyleEntry {
        istd,
        name: if name.is_empty() {
            wml_style_id.clone()
        } else {
            name
        },
        wml_style_id,
        is_paragraph_style: stk == 1,
        base_istd,
        pap_grpprl,
        chp_grpprl,
    })
}

fn read_std_name(
    std_buf: &[u8],
    cb_stdbase_in_file: usize,
    istd: u16,
    is_w95: bool,
) -> (String, usize) {
    let mut u_pos = cb_stdbase_in_file;
    if !is_w95 && u_pos + 2 <= std_buf.len() {
        let cch = r_u16(std_buf, u_pos).unwrap_or(0) as usize;
        u_pos += 2;
        let mut u16s = Vec::with_capacity(cch.min(128));
        for k in 0..cch {
            if let Some(ch) = r_u16(std_buf, u_pos + k * 2) {
                u16s.push(ch);
            }
        }
        u_pos = u_pos.saturating_add((cch + 1).saturating_mul(2));
        if (u_pos & 1) != 0 {
            u_pos += 1;
        }
        (String::from_utf16_lossy(&u16s), u_pos)
    } else if u_pos < std_buf.len() {
        let cch = std_buf[u_pos] as usize;
        u_pos += 1;
        let end = (u_pos + cch).min(std_buf.len());
        let nm = String::from_utf8_lossy(&std_buf[u_pos..end]).into_owned();
        u_pos = end + 1;
        if (u_pos & 1) != 0 {
            u_pos += 1;
        }
        (nm, u_pos)
    } else {
        (format!("Style{}", istd), u_pos)
    }
}

/// Resolves style inheritance chain (up to depth 16, cycle-safe) into effective PAP and CHP properties.
pub(crate) fn resolve_style_pap_chp(
    styles: &[DocStyleEntry],
    istd: u16,
) -> (Option<String>, DocPapProps, DocChpProps) {
    let mut chain = Vec::new();
    let mut cur = Some(istd);
    for _ in 0..16 {
        let Some(target) = cur else { break };
        if let Some(entry) = styles.iter().find(|s| s.istd == target) {
            if chain.iter().any(|e: &&DocStyleEntry| e.istd == entry.istd) {
                break;
            }
            chain.push(entry);
            cur = entry.base_istd;
        } else {
            break;
        }
    }

    let mut pap = DocPapProps::default();
    let mut chp = DocChpProps::default();
    let style_id = chain.first().map(|e| e.wml_style_id.clone());
    for entry in chain.into_iter().rev() {
        pap.apply_grpprl(&entry.pap_grpprl);
        chp.apply_grpprl(&entry.chp_grpprl);
    }
    pap.istd = istd;
    (style_id, pap, chp)
}

/// Parses `[MS-DOC]` `PlfLst` + `PlfLfo` (`LFO` + `LFOLVL` overrides) into resolved list override definitions.
pub(crate) fn parse_plcf_lists(table_stream: &[u8], fib: &WordFib) -> Vec<DocListOverride> {
    let mut out = Vec::new();
    let fc_lst = fib.fc_lcb.plf_lst.fc as usize;
    let lcb_lst = fib.fc_lcb.plf_lst.lcb as usize;
    if lcb_lst < 2
        || fc_lst >= table_stream.len()
        || fc_lst.saturating_add(lcb_lst) > table_stream.len()
    {
        return out;
    }
    let plf_lfo = match fib.fc_lcb.plf_lfo.slice(table_stream) {
        Some(v) if v.len() >= 4 => v,
        _ => return out,
    };

    // Per [MS-DOC] 2.9.190 PlfLst, lcbPlfLst covers only cLst + LSTF[cLst];
    // the LVL array (rgLvl) immediately follows fcPlfLst + lcbPlfLst in the Table stream.
    let lst_tail = &table_stream[fc_lst..];
    let c_lst = (r_u16(lst_tail, 0).unwrap_or(0) as usize).min(MAX_LISTS);
    if 2 + c_lst * 28 > lst_tail.len() {
        return out;
    }
    let lst_levels = parse_plf_lst_levels(lst_tail, c_lst);
    let c_lfo = (r_u32(plf_lfo, 0).unwrap_or(0) as usize).min(MAX_LISTS);
    let mut lfo_data_pos = 4usize.saturating_add(c_lfo.saturating_mul(16));

    for i in 0..c_lfo {
        let o = 4 + i * 16;
        if o + 16 > plf_lfo.len() {
            break;
        }
        let lsid = r_u32(plf_lfo, o).unwrap_or(0) as i32;
        let clfolvl = plf_lfo[o + 12] as usize;
        let mut levels = lst_levels
            .iter()
            .find(|(id, _)| *id == lsid)
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
        apply_lfo_level_overrides(plf_lfo, &mut lfo_data_pos, clfolvl, &mut levels);
        out.push(DocListOverride {
            ilfo: (i + 1) as u16,
            lsid,
            levels,
        });
    }
    out
}

fn parse_plf_lst_levels(plf_lst: &[u8], c_lst: usize) -> Vec<(i32, Vec<DocListLevel>)> {
    let mut lst_meta = Vec::with_capacity(c_lst);
    for i in 0..c_lst {
        let o = 2 + i * 28;
        let lsid = r_u32(plf_lst, o).unwrap_or(0) as i32;
        let flags = plf_lst[o + 26];
        let is_simple = (flags & 0x01) != 0;
        lst_meta.push((lsid, if is_simple { 1usize } else { 9usize }));
    }
    let mut lvl_pos = 2 + c_lst * 28;
    let mut lst_levels = Vec::with_capacity(c_lst);
    for (lsid, n_lvls) in lst_meta {
        let mut lvls = Vec::with_capacity(n_lvls);
        for lv_idx in 0..n_lvls {
            let Some(lvl) = read_single_lvl(plf_lst, &mut lvl_pos, lv_idx) else {
                break;
            };
            lvls.push(lvl);
        }
        lst_levels.push((lsid, lvls));
    }
    lst_levels
}

fn normalize_doc_bullet_char(u: u16, is_bullet: bool) -> char {
    if is_bullet {
        match u {
            0xF0B7 | 0x00B7 | 0x2022 => return '\u{2022}',
            0xF0FC => return '\u{2713}',
            0xF076 => return '\u{2756}',
            0xF0D8 => return '\u{27A2}',
            0xF0A7 | 0xF06E => return '\u{25AA}',
            0xF0A8 | 0xF075 => return '\u{25C6}',
            0xF06F | 0x006F => return '\u{25E6}',
            0xF02D => return '\u{2013}',
            0xF000..=0xF0FF => return '\u{2022}',
            _ => {}
        }
    }
    char::from_u32(u as u32).unwrap_or('\u{2022}')
}

fn read_single_lvl(buf: &[u8], pos: &mut usize, lv_idx: usize) -> Option<DocListLevel> {
    if *pos + 28 > buf.len() {
        return None;
    }
    let start_at = r_u32(buf, *pos).unwrap_or(1) as i32;
    let nfc = buf[*pos + 4];
    let ixch_follow = buf[*pos + 15];
    let suffix = match ixch_follow {
        1 => "space",
        2 => "nothing",
        _ => "tab",
    };
    let cb_chpx = buf[*pos + 24] as usize;
    let cb_papx = buf[*pos + 25] as usize;
    *pos += 28;

    let mut pap = DocPapProps::default();
    if *pos + cb_papx <= buf.len() {
        pap.apply_grpprl(&buf[*pos..*pos + cb_papx]);
    }
    *pos = pos.saturating_add(cb_papx).saturating_add(cb_chpx);
    if *pos + 2 > buf.len() {
        return None;
    }
    let cch = (r_u16(buf, *pos).unwrap_or(0) as usize).min(64);
    *pos += 2;
    let is_bullet = nfc == 23;
    let mut pattern = String::new();
    for k in 0..cch {
        if let Some(u) = r_u16(buf, *pos + k * 2) {
            if u < 9 {
                pattern.push_str(&format!("%{}", u + 1));
            } else {
                pattern.push(normalize_doc_bullet_char(u, is_bullet));
            }
        }
    }
    *pos = pos.saturating_add(cch.saturating_mul(2));
    if pattern.is_empty() {
        pattern = if is_bullet {
            "\u{2022}".to_string()
        } else {
            format!("%{}.", lv_idx + 1)
        };
    }
    Some(DocListLevel {
        start_at,
        nfc,
        text_pattern: pattern,
        suffix,
        dxa_left: if pap.dxa_left > 0 {
            pap.dxa_left
        } else {
            ((lv_idx as i32) + 1) * 720
        },
        dxa_hanging: if pap.dxa_first_line < 0 {
            -pap.dxa_first_line
        } else {
            360
        },
    })
}

fn apply_lfo_level_overrides(
    plf_lfo: &[u8],
    pos: &mut usize,
    clfolvl: usize,
    levels: &mut [DocListLevel],
) {
    if *pos + 4 <= plf_lfo.len() {
        *pos += 4;
    }
    for _ in 0..clfolvl.min(9) {
        if *pos + 12 > plf_lfo.len() {
            break;
        }
        let i_start_at = r_u32(plf_lfo, *pos).unwrap_or(1) as i32;
        let grf = r_u32(plf_lfo, *pos + 4).unwrap_or(0);
        let ilvl = (grf & 0x0F) as usize;
        let f_start_at = (grf & 0x10) != 0;
        let f_formatting = (grf & 0x20) != 0;
        *pos += 12;
        if f_formatting {
            if let Some(mut lvl) = read_single_lvl(plf_lfo, pos, ilvl) {
                if f_start_at {
                    lvl.start_at = i_start_at;
                }
                if ilvl < levels.len() {
                    levels[ilvl] = lvl;
                }
            }
        } else if f_start_at && ilvl < levels.len() {
            levels[ilvl].start_at = i_start_at;
        }
    }
}
