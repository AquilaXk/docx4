// SPDX-License-Identifier: MIT OR Apache-2.0
//! SWAR (`u64` 8-byte word-at-a-time) UTF-8 validator, XML 1.0 character screener,
//! ASCII/XML delimiter scanner, and fast entity unescaper/escaper.

use crate::{is_valid_xml10_char, XmlError};

const LO_U64: u64 = 0x0101_0101_0101_0101;
const HI_U64: u64 = 0x8080_8080_8080_8080;

/// Broadcasts a single byte across all 8 lanes of a `u64` word.
#[inline(always)]
pub const fn splat_u64(b: u8) -> u64 {
    (b as u64).wrapping_mul(LO_U64)
}

/// Returns a bitmask with the MSB (`0x80`) set in every byte lane of `word` equal to zero.
#[inline(always)]
pub const fn has_zero_byte_u64(word: u64) -> u64 {
    word.wrapping_sub(LO_U64) & !word & HI_U64
}

/// Returns a bitmask with the MSB (`0x80`) set in every byte lane matching `needle`.
#[inline(always)]
pub const fn eq_byte_mask_u64(word: u64, needle: u8) -> u64 {
    has_zero_byte_u64(word ^ splat_u64(needle))
}

/// Returns a bitmask with the MSB (`0x80`) set in every ASCII byte lane strictly less than `limit`
/// (`limit <= 0x80`), using borrow-free lane isolation (`(word | HI_U64) - splat(limit)`).
#[inline(always)]
pub const fn lt_ascii_mask_u64(word: u64, limit: u8) -> u64 {
    let diff = (word | HI_U64).wrapping_sub(splat_u64(limit));
    (!diff) & !word & HI_U64
}

/// Converts a lane-MSB bitmask (`0x80` in matching little-endian lanes) into the first matching byte offset.
#[inline(always)]
pub const fn first_lane_index_u64(mask: u64) -> usize {
    (mask.trailing_zeros() >> 3) as usize
}

/// Loads 8 little-endian bytes starting at `offset` without unsafe code.
#[inline(always)]
fn load_u64_le(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ])
}

/// Result of scanning an XML text segment for `<`, `&`, and `\r`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextScanResult {
    pub stop_offset: usize,
    pub has_entity: bool,
    pub has_cr: bool,
}

/// Result of scanning a quoted XML attribute value for its closing quote, `&`, `<`, or whitespace normalization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttrScanResult {
    pub value_len: usize,
    pub has_entity: bool,
    pub has_norm_ws: bool,
}

/// Finds the first occurrence of `needle` in `hay` using 8-byte SWAR parallel byte matching.
#[inline]
pub fn find_byte_swar(hay: &[u8], needle: u8) -> Option<usize> {
    let mut i = 0usize;
    let len = hay.len();
    let needle_splat = splat_u64(needle);
    while i + 8 <= len {
        let word = load_u64_le(hay, i);
        let m = has_zero_byte_u64(word ^ needle_splat);
        if m != 0 {
            return Some(i + first_lane_index_u64(m));
        }
        i += 8;
    }
    while i < len {
        if hay[i] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Finds the first occurrence of either `a` or `b` in `hay` using 8-byte SWAR matching.
#[inline]
pub fn find_byte2_swar(hay: &[u8], a: u8, b: u8) -> Option<(usize, u8)> {
    let mut i = 0usize;
    let len = hay.len();
    let sa = splat_u64(a);
    let sb = splat_u64(b);
    while i + 8 <= len {
        let w = load_u64_le(hay, i);
        let m = has_zero_byte_u64(w ^ sa) | has_zero_byte_u64(w ^ sb);
        if m != 0 {
            let idx = i + first_lane_index_u64(m);
            return Some((idx, hay[idx]));
        }
        i += 8;
    }
    while i < len {
        let c = hay[i];
        if c == a || c == b {
            return Some((i, c));
        }
        i += 1;
    }
    None
}

/// Finds the first XML structural delimiter (`<`, `>`, `&`, `"`, `'`, `\r`, `\n`) using SWAR.
#[inline]
pub fn find_any_xml_delim_swar(hay: &[u8]) -> Option<(usize, u8)> {
    let mut i = 0usize;
    let len = hay.len();
    while i + 8 <= len {
        let w = load_u64_le(hay, i);
        let m = eq_byte_mask_u64(w, b'<')
            | eq_byte_mask_u64(w, b'>')
            | eq_byte_mask_u64(w, b'&')
            | eq_byte_mask_u64(w, b'"')
            | eq_byte_mask_u64(w, b'\'')
            | eq_byte_mask_u64(w, b'\r')
            | eq_byte_mask_u64(w, b'\n');
        if m != 0 {
            let idx = i + first_lane_index_u64(m);
            return Some((idx, hay[idx]));
        }
        i += 8;
    }
    while i < len {
        let b = hay[i];
        if matches!(b, b'<' | b'>' | b'&' | b'"' | b'\'' | b'\r' | b'\n') {
            return Some((i, b));
        }
        i += 1;
    }
    None
}

/// Scans an XML text slice until the next `<`, tracking whether `&` or `\r` occurred before it.
#[inline]
pub fn scan_text_delimiters_swar(hay: &[u8]) -> TextScanResult {
    let mut i = 0usize;
    let len = hay.len();
    let mut has_entity = false;
    let mut has_cr = false;
    let s_lt = splat_u64(b'<');
    let s_amp = splat_u64(b'&');
    let s_cr = splat_u64(b'\r');

    while i + 8 <= len {
        let w = load_u64_le(hay, i);
        let m_lt = has_zero_byte_u64(w ^ s_lt);
        let m_amp = has_zero_byte_u64(w ^ s_amp);
        let m_cr = has_zero_byte_u64(w ^ s_cr);
        if m_lt != 0 {
            let lt_lane = first_lane_index_u64(m_lt);
            let before_mask = mask_before_lane(lt_lane);
            if (m_amp & before_mask) != 0 {
                has_entity = true;
            }
            if (m_cr & before_mask) != 0 {
                has_cr = true;
            }
            return TextScanResult {
                stop_offset: i + lt_lane,
                has_entity,
                has_cr,
            };
        }
        if m_amp != 0 {
            has_entity = true;
        }
        if m_cr != 0 {
            has_cr = true;
        }
        i += 8;
    }
    scan_text_delimiters_tail(hay, i, has_entity, has_cr)
}

#[inline(always)]
const fn mask_before_lane(lane: usize) -> u64 {
    if lane == 0 {
        0
    } else if lane >= 8 {
        u64::MAX
    } else {
        (1u64 << (lane * 8)) - 1
    }
}

#[inline]
fn scan_text_delimiters_tail(
    hay: &[u8],
    mut i: usize,
    mut has_entity: bool,
    mut has_cr: bool,
) -> TextScanResult {
    while i < hay.len() {
        match hay[i] {
            b'<' => {
                return TextScanResult {
                    stop_offset: i,
                    has_entity,
                    has_cr,
                };
            }
            b'&' => has_entity = true,
            b'\r' => has_cr = true,
            _ => {}
        }
        i += 1;
    }
    TextScanResult {
        stop_offset: hay.len(),
        has_entity,
        has_cr,
    }
}

/// Scans a quoted attribute body starting immediately after the opening quote byte.
#[inline]
pub fn scan_attr_value_swar(hay: &[u8], quote: u8) -> Result<AttrScanResult, XmlError> {
    let mut i = 0usize;
    let len = hay.len();
    let mut has_entity = false;
    let mut has_norm_ws = false;
    let s_q = splat_u64(quote);
    let s_lt = splat_u64(b'<');
    let s_amp = splat_u64(b'&');

    while i + 8 <= len {
        let w = load_u64_le(hay, i);
        let m_q = has_zero_byte_u64(w ^ s_q);
        let m_lt = has_zero_byte_u64(w ^ s_lt);
        let m_amp = has_zero_byte_u64(w ^ s_amp);
        let m_ws =
            eq_byte_mask_u64(w, b'\r') | eq_byte_mask_u64(w, b'\n') | eq_byte_mask_u64(w, b'\t');
        if (m_q | m_lt) != 0 {
            let stop_q = if m_q != 0 {
                first_lane_index_u64(m_q)
            } else {
                8
            };
            let stop_lt = if m_lt != 0 {
                first_lane_index_u64(m_lt)
            } else {
                8
            };
            if stop_lt < stop_q {
                return Err(XmlError::MalformedSyntax(
                    "unescaped '<' in attribute value",
                ));
            }
            let before = mask_before_lane(stop_q);
            if (m_amp & before) != 0 {
                has_entity = true;
            }
            if (m_ws & before) != 0 {
                has_norm_ws = true;
            }
            return Ok(AttrScanResult {
                value_len: i + stop_q,
                has_entity,
                has_norm_ws,
            });
        }
        has_entity |= m_amp != 0;
        has_norm_ws |= m_ws != 0;
        i += 8;
    }
    scan_attr_value_tail(hay, i, quote, has_entity, has_norm_ws)
}

#[inline]
fn scan_attr_value_tail(
    hay: &[u8],
    mut i: usize,
    quote: u8,
    mut has_entity: bool,
    mut has_norm_ws: bool,
) -> Result<AttrScanResult, XmlError> {
    while i < hay.len() {
        let b = hay[i];
        if b == quote {
            return Ok(AttrScanResult {
                value_len: i,
                has_entity,
                has_norm_ws,
            });
        }
        if b == b'<' {
            return Err(XmlError::MalformedSyntax(
                "unescaped '<' in attribute value",
            ));
        }
        if b == b'&' {
            has_entity = true;
        } else if matches!(b, b'\r' | b'\n' | b'\t') {
            has_norm_ws = true;
        }
        i += 1;
    }
    Err(XmlError::MalformedSyntax("unterminated attribute value"))
}

/// Counts leading XML whitespace bytes (`' '`, `'\t'`, `'\r'`, `'\n'`) using 8-byte SWAR chunks.
#[inline]
pub fn count_leading_xml_ws_swar(bytes: &[u8]) -> usize {
    let mut i = 0usize;
    let len = bytes.len();
    let sp = splat_u64(b' ');
    while i + 8 <= len {
        let w = load_u64_le(bytes, i);
        if w == sp {
            i += 8;
            continue;
        }
        let ws_mask = eq_byte_mask_u64(w, b' ')
            | eq_byte_mask_u64(w, b'\t')
            | eq_byte_mask_u64(w, b'\r')
            | eq_byte_mask_u64(w, b'\n');
        let non_ws = (!ws_mask) & HI_U64;
        if non_ws != 0 {
            return i + first_lane_index_u64(non_ws);
        }
        i += 8;
    }
    while i < len && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    i
}

/// Validates RFC 3629 UTF-8 with an 8-byte SWAR ASCII fast path, returning the offending byte offset on error.
pub fn validate_utf8_swar(bytes: &[u8]) -> Result<(), usize> {
    let mut i = 0usize;
    let len = bytes.len();
    while i < len {
        if i + 8 <= len {
            let w = load_u64_le(bytes, i);
            if (w & HI_U64) == 0 {
                i += 8;
                continue;
            }
            let first_hi = first_lane_index_u64(w & HI_U64);
            i += first_hi;
        } else if bytes[i] < 0x80 {
            i += 1;
            continue;
        }
        i = validate_utf8_multibyte_step(bytes, i)?;
    }
    Ok(())
}

/// Validates one multi-byte UTF-8 sequence at `i` per RFC 3629 and returns the next byte offset.
#[inline]
fn validate_utf8_multibyte_step(bytes: &[u8], i: usize) -> Result<usize, usize> {
    let b0 = bytes[i];
    if (0xC2..=0xDF).contains(&b0) {
        if i + 1 >= bytes.len() || (bytes[i + 1] & 0xC0) != 0x80 {
            return Err(i);
        }
        return Ok(i + 2);
    }
    if (0xE0..=0xEF).contains(&b0) {
        if i + 2 >= bytes.len() {
            return Err(i);
        }
        let b1 = bytes[i + 1];
        let b2 = bytes[i + 2];
        let valid_b1 = match b0 {
            0xE0 => (0xA0..=0xBF).contains(&b1),
            0xED => (0x80..=0x9F).contains(&b1),
            _ => (0x80..=0xBF).contains(&b1),
        };
        if !valid_b1 || (b2 & 0xC0) != 0x80 {
            return Err(i);
        }
        return Ok(i + 3);
    }
    if (0xF0..=0xF4).contains(&b0) {
        if i + 3 >= bytes.len() {
            return Err(i);
        }
        let b1 = bytes[i + 1];
        let b2 = bytes[i + 2];
        let b3 = bytes[i + 3];
        let valid_b1 = match b0 {
            0xF0 => (0x90..=0xBF).contains(&b1),
            0xF4 => (0x80..=0x8F).contains(&b1),
            _ => (0x80..=0xBF).contains(&b1),
        };
        if !valid_b1 || (b2 & 0xC0) != 0x80 || (b3 & 0xC0) != 0x80 {
            return Err(i);
        }
        return Ok(i + 4);
    }
    Err(i)
}

/// Validates a byte slice as UTF-8 via SWAR and returns a `&str` slice using safe std verification only when needed.
pub(crate) fn validate_utf8_str_swar(bytes: &[u8]) -> Result<&str, usize> {
    validate_utf8_swar(bytes)?;
    std::str::from_utf8(bytes).map_err(|e| e.valid_up_to())
}

/// Checks XML 1.0 character validity across `src` using 8-byte SWAR C0 control screening.
pub fn validate_xml10_str_swar(src: &str) -> Result<(), usize> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    while i + 8 <= len {
        let w = load_u64_le(bytes, i);
        let non_ascii = w & HI_U64;
        let ctrl = lt_ascii_mask_u64(w, 0x20);
        if (non_ascii | ctrl) == 0 {
            i += 8;
            continue;
        }
        if ctrl != 0 {
            let allowed = eq_byte_mask_u64(w, b'\t')
                | eq_byte_mask_u64(w, b'\n')
                | eq_byte_mask_u64(w, b'\r');
            let bad_ctrl = ctrl & !allowed;
            if bad_ctrl != 0
                && (non_ascii == 0
                    || first_lane_index_u64(bad_ctrl) < first_lane_index_u64(non_ascii))
            {
                return Err(i + first_lane_index_u64(bad_ctrl));
            }
        }
        if non_ascii != 0 {
            let lane = first_lane_index_u64(non_ascii);
            i += lane;
            let ch = src[i..].chars().next().ok_or(i)?;
            if !is_valid_xml10_char(ch) {
                return Err(i);
            }
            i += ch.len_utf8();
        } else {
            i += 8;
        }
    }
    validate_xml10_tail(src, i)
}

fn validate_xml10_tail(src: &str, start: usize) -> Result<(), usize> {
    for (rel, ch) in src[start..].char_indices() {
        if !is_valid_xml10_char(ch) {
            return Err(start + rel);
        }
    }
    Ok(())
}

/// Fast SWAR-accelerated XML entity unescaper with optional CRLF-to-LF normalization.
pub fn fast_unescape_xml_swar(raw: &str, normalize_crlf: bool) -> Result<String, XmlError> {
    let bytes = raw.as_bytes();
    let first = if normalize_crlf {
        find_byte2_swar(bytes, b'&', b'\r').map(|(idx, _)| idx)
    } else {
        find_byte_swar(bytes, b'&')
    };
    let Some(mut pos) = first else {
        return Ok(raw.to_string());
    };
    let mut out = String::with_capacity(raw.len());
    out.push_str(&raw[..pos]);
    while pos < bytes.len() {
        if bytes[pos] == b'\r' && normalize_crlf {
            out.push('\n');
            pos += if pos + 1 < bytes.len() && bytes[pos + 1] == b'\n' {
                2
            } else {
                1
            };
        } else if bytes[pos] == b'&' {
            let (ch, next_pos) = decode_single_entity(raw, pos)?;
            out.push(ch);
            pos = next_pos;
        }
        let next = if normalize_crlf {
            find_byte2_swar(&bytes[pos..], b'&', b'\r').map(|(r, _)| r)
        } else {
            find_byte_swar(&bytes[pos..], b'&')
        };
        match next {
            Some(rel) => {
                out.push_str(&raw[pos..pos + rel]);
                pos += rel;
            }
            None => {
                out.push_str(&raw[pos..]);
                break;
            }
        }
    }
    Ok(out)
}

fn decode_single_entity(raw: &str, amp_pos: usize) -> Result<(char, usize), XmlError> {
    let after = &raw.as_bytes()[amp_pos + 1..];
    let semi_rel =
        find_byte_swar(after, b';').ok_or(XmlError::MalformedSyntax("unterminated XML entity"))?;
    let entity = &raw[amp_pos + 1..amp_pos + 1 + semi_rel];
    let ch = match entity {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ if entity.starts_with("#x") || entity.starts_with("#X") => decode_char_ref_code(
            u32::from_str_radix(&entity[2..], 16)
                .map_err(|_| XmlError::MalformedSyntax("bad hex char entity"))?,
        )?,
        _ if entity.starts_with('#') => decode_char_ref_code(
            entity[1..]
                .parse::<u32>()
                .map_err(|_| XmlError::MalformedSyntax("bad decimal char entity"))?,
        )?,
        _ => return Err(XmlError::DtdForbidden),
    };
    Ok((ch, amp_pos + 1 + semi_rel + 1))
}

#[inline]
fn decode_char_ref_code(code: u32) -> Result<char, XmlError> {
    let ch = char::from_u32(code).ok_or(XmlError::MalformedSyntax("invalid Unicode scalar"))?;
    if !is_valid_xml10_char(ch) {
        return Err(XmlError::MalformedSyntax(
            "forbidden XML 1.0 character entity",
        ));
    }
    Ok(ch)
}

/// Bulk-copies XML text using SWAR scanning to skip clean spans when escaping `<`, `>`, `&`.
pub fn fast_escape_text_swar(s: &str, out: &mut String) {
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut copied = 0usize;
    let mut i = 0usize;
    let s_lt = splat_u64(b'<');
    let s_gt = splat_u64(b'>');
    let s_amp = splat_u64(b'&');
    while i + 8 <= len {
        let w = load_u64_le(bytes, i);
        let m = has_zero_byte_u64(w ^ s_lt)
            | has_zero_byte_u64(w ^ s_gt)
            | has_zero_byte_u64(w ^ s_amp);
        if m == 0 {
            i += 8;
            continue;
        }
        let hit = i + first_lane_index_u64(m);
        out.push_str(&s[copied..hit]);
        push_escaped_byte(bytes[hit], out);
        copied = hit + 1;
        i = copied;
    }
    while i < len {
        if matches!(bytes[i], b'<' | b'>' | b'&') {
            out.push_str(&s[copied..i]);
            push_escaped_byte(bytes[i], out);
            copied = i + 1;
        }
        i += 1;
    }
    if copied < len {
        out.push_str(&s[copied..]);
    }
}

/// Bulk-copies XML attribute text using SWAR scanning to skip clean spans when escaping
/// `<`, `>`, `&`, `"`, and XML 1.0 §3.3.3 whitespace characters (`\t`, `\n`, `\r`) so
/// roundtripped attribute values never silently collapse newlines/tabs into spaces.
pub fn fast_escape_attr_swar(s: &str, out: &mut String) {
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut copied = 0usize;
    let mut i = 0usize;
    let s_lt = splat_u64(b'<');
    let s_gt = splat_u64(b'>');
    let s_amp = splat_u64(b'&');
    let s_q = splat_u64(b'"');
    let s_tab = splat_u64(b'\t');
    let s_lf = splat_u64(b'\n');
    let s_cr = splat_u64(b'\r');
    while i + 8 <= len {
        let w = load_u64_le(bytes, i);
        let m = has_zero_byte_u64(w ^ s_lt)
            | has_zero_byte_u64(w ^ s_gt)
            | has_zero_byte_u64(w ^ s_amp)
            | has_zero_byte_u64(w ^ s_q)
            | has_zero_byte_u64(w ^ s_tab)
            | has_zero_byte_u64(w ^ s_lf)
            | has_zero_byte_u64(w ^ s_cr);
        if m == 0 {
            i += 8;
            continue;
        }
        let hit = i + first_lane_index_u64(m);
        out.push_str(&s[copied..hit]);
        push_escaped_attr_byte(bytes[hit], out);
        copied = hit + 1;
        i = copied;
    }
    while i < len {
        if matches!(bytes[i], b'<' | b'>' | b'&' | b'"' | b'\t' | b'\n' | b'\r') {
            out.push_str(&s[copied..i]);
            push_escaped_attr_byte(bytes[i], out);
            copied = i + 1;
        }
        i += 1;
    }
    if copied < len {
        out.push_str(&s[copied..]);
    }
}

#[inline]
fn push_escaped_byte(b: u8, out: &mut String) {
    match b {
        b'&' => out.push_str("&amp;"),
        b'<' => out.push_str("&lt;"),
        b'>' => out.push_str("&gt;"),
        b'"' => out.push_str("&quot;"),
        _ => out.push(b as char),
    }
}

#[inline]
fn push_escaped_attr_byte(b: u8, out: &mut String) {
    match b {
        b'&' => out.push_str("&amp;"),
        b'<' => out.push_str("&lt;"),
        b'>' => out.push_str("&gt;"),
        b'"' => out.push_str("&quot;"),
        b'\t' => out.push_str("&#x9;"),
        b'\n' => out.push_str("&#xA;"),
        b'\r' => out.push_str("&#xD;"),
        _ => out.push(b as char),
    }
}

/// Finds the first occurrence of `needle` in `hay` using SWAR first-byte acceleration.
pub fn find_subslice_swar(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if needle.len() > hay.len() {
        return None;
    }
    let first = needle[0];
    let limit = hay.len() - needle.len() + 1;
    let mut pos = 0usize;
    while pos < limit {
        let rel = find_byte_swar(&hay[pos..limit], first)?;
        let candidate = pos + rel;
        if &hay[candidate..candidate + needle.len()] == needle {
            return Some(candidate);
        }
        pos = candidate + 1;
    }
    None
}

/// Scalar reference implementation of text delimiter scanning for differential tests and benchmarks.
pub fn scan_text_delimiters_scalar(hay: &[u8]) -> TextScanResult {
    let mut has_entity = false;
    let mut has_cr = false;
    for (idx, &b) in hay.iter().enumerate() {
        match b {
            b'<' => {
                return TextScanResult {
                    stop_offset: idx,
                    has_entity,
                    has_cr,
                };
            }
            b'&' => has_entity = true,
            b'\r' => has_cr = true,
            _ => {}
        }
    }
    TextScanResult {
        stop_offset: hay.len(),
        has_entity,
        has_cr,
    }
}

#[cfg(test)]
mod attr_ws_tests {
    use super::*;

    #[test]
    fn fast_escape_attr_swar_escapes_tab_lf_and_cr_per_xml_3_3_3() {
        let mut out = String::new();
        fast_escape_attr_swar("line1\nline2\tcol\r\n&\"<", &mut out);
        assert_eq!(out, "line1&#xA;line2&#x9;col&#xD;&#xA;&amp;&quot;&lt;");
    }
}
