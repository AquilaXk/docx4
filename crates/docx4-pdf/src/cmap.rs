// SPDX-License-Identifier: MIT OR Apache-2.0
//! Adobe `/ToUnicode` CMap compiler, `bfrange`/`bfchar` optimizer, RTL/Thai normalizer, and round-trip parser.

use std::collections::BTreeMap;
use std::fmt::Write as _;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CMapEntry {
    pub cid: u16,
    pub unicode_text: String,
    pub width_1000: u16,
}

#[derive(Debug, Clone, Default)]
pub struct UnicodeCMapTable {
    text_to_cid: BTreeMap<String, (u16, u16)>,
    ordered: Vec<CMapEntry>,
}

impl UnicodeCMapTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.ordered.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ordered.is_empty()
    }

    pub fn entries(&self) -> &[CMapEntry] {
        &self.ordered
    }

    pub fn intern_char(&mut self, ch: char, width_1000: u16) -> u16 {
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        self.intern_cluster(s, width_1000)
    }

    pub fn intern_cluster(&mut self, cluster: &str, width_1000: u16) -> u16 {
        let normalized = normalize_pdf_unicode_cluster(cluster);
        if let Some(&(cid, _)) = self.text_to_cid.get(&normalized) {
            return cid;
        }
        let next = (self.ordered.len() + 1).min(65534) as u16;
        self.text_to_cid
            .insert(normalized.clone(), (next, width_1000));
        self.ordered.push(CMapEntry {
            cid: next,
            unicode_text: normalized,
            width_1000,
        });
        next
    }

    pub(crate) fn intern_explicit_cid(&mut self, cid: u16, cluster: &str, width_1000: u16) {
        let normalized = normalize_pdf_unicode_cluster(cluster);
        if self.ordered.iter().any(|e| e.cid == cid) {
            return;
        }
        self.text_to_cid
            .entry(normalized.clone())
            .or_insert((cid, width_1000));
        self.ordered.push(CMapEntry {
            cid,
            unicode_text: normalized,
            width_1000,
        });
    }

    pub fn compile_cmap_bytes(&self) -> Vec<u8> {
        let mut sorted = self.ordered.clone();
        sorted.sort_by_key(|e| e.cid);

        let mut ranges: Vec<(u16, u16, u16)> = Vec::new();
        let mut singles: Vec<(u16, String)> = Vec::new();

        let mut idx = 0usize;
        while idx < sorted.len() {
            let first = &sorted[idx];
            if let Some(first_u16) = single_bmp_unit(&first.unicode_text) {
                let mut run_end = idx;
                while run_end + 1 < sorted.len() {
                    let prev = &sorted[run_end];
                    let nxt = &sorted[run_end + 1];
                    let nxt_u16 = match single_bmp_unit(&nxt.unicode_text) {
                        Some(u) => u,
                        None => break,
                    };
                    let prev_u16 = single_bmp_unit(&prev.unicode_text).unwrap_or(0);
                    let same_high_byte = (first.cid >> 8) == (nxt.cid >> 8);
                    if nxt.cid == prev.cid.saturating_add(1)
                        && nxt_u16 == prev_u16.saturating_add(1)
                        && same_high_byte
                    {
                        run_end += 1;
                    } else {
                        break;
                    }
                }
                if run_end >= idx + 2 {
                    ranges.push((first.cid, sorted[run_end].cid, first_u16));
                    idx = run_end + 1;
                    continue;
                }
            }
            singles.push((first.cid, encode_utf16be_hex_no_bom(&first.unicode_text)));
            idx += 1;
        }

        let mut cmap = String::with_capacity(512 + sorted.len() * 24);
        cmap.push_str(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
        );

        for chunk in ranges.chunks(100) {
            let _ = writeln!(cmap, "{} beginbfrange", chunk.len());
            for &(c0, c1, u0) in chunk {
                let _ = writeln!(cmap, "<{:04X}> <{:04X}> <{:04X}>", c0, c1, u0);
            }
            cmap.push_str("endbfrange\n");
        }

        for chunk in singles.chunks(100) {
            let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
            for (cid, hex_utf16) in chunk {
                let _ = writeln!(cmap, "<{:04X}> <{}>", cid, hex_utf16);
            }
            cmap.push_str("endbfchar\n");
        }

        cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        cmap.into_bytes()
    }

    pub(crate) fn format_pdf_widths_array(&self) -> String {
        let mut sorted = self.ordered.clone();
        sorted.sort_by_key(|e| e.cid);
        let mut out = String::with_capacity(sorted.len() * 10);
        let mut i = 0usize;
        while i < sorted.len() {
            let start_cid = sorted[i].cid;
            let mut end = i;
            while end + 1 < sorted.len() && sorted[end + 1].cid == sorted[end].cid + 1 {
                end += 1;
            }
            let _ = write!(out, "{} [", start_cid);
            for (k, entry) in sorted[i..=end].iter().enumerate() {
                if k > 0 {
                    out.push(' ');
                }
                let _ = write!(out, "{}", entry.width_1000);
            }
            out.push_str("] ");
            i = end + 1;
        }
        if out.ends_with(' ') {
            out.pop();
        }
        out
    }
}

fn single_bmp_unit(s: &str) -> Option<u16> {
    let mut chars = s.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let cp = ch as u32;
    if cp <= 0xFFFF && !(0xD800..=0xDFFF).contains(&cp) {
        Some(cp as u16)
    } else {
        None
    }
}

pub fn encode_utf16be_hex_no_bom(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 4);
    let mut buf = [0u16; 2];
    for ch in s.chars() {
        for u in ch.encode_utf16(&mut buf) {
            let _ = write!(out, "{:04X}", *u);
        }
    }
    if out.is_empty() {
        out.push_str("0020");
    }
    out
}

pub fn normalize_pdf_unicode_cluster(cluster: &str) -> String {
    let mut out = String::with_capacity(cluster.len());
    for ch in cluster.chars() {
        match ch {
            '\u{0E33}' => {
                out.push('\u{0E4D}');
                out.push('\u{0E32}');
            }
            '\u{0EB3}' => {
                out.push('\u{0ECD}');
                out.push('\u{0EB2}');
            }
            '\u{FB00}' => out.push_str("ff"),
            '\u{FB01}' => out.push_str("fi"),
            '\u{FB02}' => out.push_str("fl"),
            '\u{FB03}' => out.push_str("ffi"),
            '\u{FB04}' => out.push_str("ffl"),
            c => out.push(c),
        }
    }
    out
}

pub fn reverse_rtl_visual_cluster(s: &str) -> String {
    s.chars().rev().collect()
}

pub fn format_actual_text_bdc(actual: &str) -> String {
    format!(
        "/Span << /ActualText <FEFF{}> >> BDC",
        encode_utf16be_hex_no_bom(actual)
    )
}

pub fn parse_tounicode_cmap(cmap_bytes: &[u8]) -> Result<BTreeMap<u16, String>, crate::PdfError> {
    parse_tounicode_cmap_inner(cmap_bytes).map_err(crate::PdfError::from)
}

fn parse_tounicode_cmap_inner(cmap_bytes: &[u8]) -> Result<BTreeMap<u16, String>, String> {
    let text = std::str::from_utf8(cmap_bytes).map_err(|_| String::from("invalid UTF-8 CMap"))?;
    let mut out = BTreeMap::new();
    let mut in_bfchar = false;
    let mut in_bfrange = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.ends_with("beginbfchar") {
            in_bfchar = true;
            in_bfrange = false;
            continue;
        }
        if line == "endbfchar" {
            in_bfchar = false;
            continue;
        }
        if line.ends_with("beginbfrange") {
            in_bfrange = true;
            in_bfchar = false;
            continue;
        }
        if line == "endbfrange" {
            in_bfrange = false;
            continue;
        }
        if in_bfchar {
            let tokens = extract_hex_tokens(line);
            if tokens.len() >= 2 {
                let cid = u16::from_str_radix(&tokens[0], 16)
                    .map_err(|_| String::from("bad bfchar CID"))?;
                let decoded = decode_utf16be_hex(&tokens[1])?;
                out.insert(cid, decoded);
            }
        } else if in_bfrange {
            let tokens = extract_hex_tokens(line);
            if tokens.len() >= 3 {
                let c0 = u16::from_str_radix(&tokens[0], 16)
                    .map_err(|_| String::from("bad bfrange start"))?;
                let c1 = u16::from_str_radix(&tokens[1], 16)
                    .map_err(|_| String::from("bad bfrange end"))?;
                if line.contains('[') {
                    for (offset, tok) in tokens[2..].iter().enumerate() {
                        let cid = c0.saturating_add(offset as u16);
                        if cid > c1 {
                            break;
                        }
                        out.insert(cid, decode_utf16be_hex(tok)?);
                    }
                } else {
                    let base_u16 = u16::from_str_radix(&tokens[2], 16)
                        .map_err(|_| String::from("bad bfrange target"))?;
                    for cid in c0..=c1 {
                        let delta = cid - c0;
                        let cp = base_u16.saturating_add(delta) as u32;
                        if let Some(ch) = char::from_u32(cp) {
                            out.insert(cid, ch.to_string());
                        }
                    }
                }
            }
        }
    }
    Ok(out)
}

fn extract_hex_tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut inside = false;
    for ch in line.chars() {
        if ch == '<' {
            inside = true;
            cur.clear();
        } else if ch == '>' {
            if inside {
                out.push(cur.clone());
                inside = false;
            }
        } else if inside && !ch.is_whitespace() {
            cur.push(ch);
        }
    }
    out
}

fn decode_utf16be_hex(hex: &str) -> Result<String, String> {
    if !hex.len().is_multiple_of(4) {
        return Err(String::from("UTF-16BE hex length not divisible by 4"));
    }
    let mut units = Vec::with_capacity(hex.len() / 4);
    let mut i = 0usize;
    while i < hex.len() {
        let u = u16::from_str_radix(&hex[i..i + 4], 16)
            .map_err(|_| String::from("invalid hex digit in UTF-16BE"))?;
        units.push(u);
        i += 4;
    }
    String::from_utf16(&units).map_err(|_| String::from("unpaired surrogate in CMap entry"))
}
