// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsoDateTimeUtc {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub tz_offset_minutes: i16,
}

impl IsoDateTimeUtc {
    pub fn format_w3cdtf(&self) -> String {
        if self.tz_offset_minutes == 0 {
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                self.year, self.month, self.day, self.hour, self.minute, self.second
            )
        } else {
            let sign = if self.tz_offset_minutes >= 0 {
                '+'
            } else {
                '-'
            };
            let abs = self.tz_offset_minutes.unsigned_abs();
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{:02}:{:02}",
                self.year,
                self.month,
                self.day,
                self.hour,
                self.minute,
                self.second,
                sign,
                abs / 60,
                abs % 60
            )
        }
    }
}

pub fn is_gregorian_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub fn days_in_gregorian_month(year: i32, month: u8) -> Option<u8> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if is_gregorian_leap_year(year) { 29 } else { 28 }),
        _ => None,
    }
}

pub fn parse_xsd_datetime(raw: &str) -> Option<IsoDateTimeUtc> {
    let s = raw.trim();
    let (date_part, time_tz_part) = s.split_once('T').or_else(|| s.split_once(' '))?;
    let mut d_it = date_part.split('-');
    let year: i32 = d_it.next()?.parse().ok()?;
    let month: u8 = d_it.next()?.parse().ok()?;
    let day: u8 = d_it.next()?.parse().ok()?;
    if d_it.next().is_some() {
        return None;
    }
    let max_day = days_in_gregorian_month(year, month)?;
    if day == 0 || day > max_day {
        return None;
    }

    let (time_part, tz_offset_minutes) = if let Some(stripped) = time_tz_part.strip_suffix('Z') {
        (stripped, 0i16)
    } else if let Some(stripped) = time_tz_part.strip_suffix('z') {
        (stripped, 0i16)
    } else if let Some(plus_idx) = time_tz_part.rfind('+') {
        let off = parse_tz_hm(&time_tz_part[plus_idx + 1..])?;
        (&time_tz_part[..plus_idx], off)
    } else if let Some(minus_idx) = time_tz_part.rfind('-') {
        let off = parse_tz_hm(&time_tz_part[minus_idx + 1..])?;
        (&time_tz_part[..minus_idx], -off)
    } else {
        (time_tz_part, 0i16)
    };

    let mut t_it = time_part.split(':');
    let hour: u8 = t_it.next()?.parse().ok()?;
    let minute: u8 = t_it.next()?.parse().ok()?;
    let sec_raw = t_it.next()?;
    if t_it.next().is_some() {
        return None;
    }
    let sec_int_str = sec_raw.split('.').next().unwrap_or(sec_raw);
    let second: u8 = sec_int_str.parse().ok()?;
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }

    Some(IsoDateTimeUtc {
        year,
        month,
        day,
        hour,
        minute,
        second,
        tz_offset_minutes,
    })
}

fn parse_tz_hm(s: &str) -> Option<i16> {
    let (h_s, m_s) = match s.split_once(':') {
        Some(pair) => pair,
        None if s.len() == 4 => (&s[0..2], &s[2..4]),
        None => return None,
    };
    let h: i16 = h_s.parse().ok()?;
    let m: i16 = m_s.parse().ok()?;
    if !(0..=14).contains(&h) || !(0..=59).contains(&m) {
        return None;
    }
    Some(h * 60 + m)
}

pub fn parse_st_on_off(raw: Option<&str>) -> Option<bool> {
    match raw {
        None => Some(true),
        Some(v) => match v.trim() {
            "1" | "true" | "on" | "yes" => Some(true),
            "0" | "false" | "off" | "no" => Some(false),
            _ => None,
        },
    }
}

pub fn is_valid_st_guid(raw: &str) -> bool {
    let s = raw.trim();
    let core = if s.starts_with('{') && s.ends_with('}') && s.len() == 38 {
        &s[1..37]
    } else if s.len() == 36 {
        s
    } else {
        return false;
    };
    for (idx, b) in core.bytes().enumerate() {
        if idx == 8 || idx == 13 || idx == 18 || idx == 23 {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

pub fn is_valid_xml_ncname(s: &str) -> bool {
    let mut chars = s.chars();
    let first = match chars.next() {
        Some(c) => c,
        None => return false,
    };
    if !(first == '_' || first.is_alphabetic()) {
        return false;
    }
    chars.all(|c| c == '_' || c == '-' || c == '.' || c.is_alphanumeric())
}

pub fn is_valid_bcp47_lang_tag(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || s.len() > 35 {
        return false;
    }
    let subtags: Vec<&str> = s.split('-').collect();
    if subtags.is_empty() {
        return false;
    }
    let primary = subtags[0];
    if !(2..=8).contains(&primary.len()) || !primary.bytes().all(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    subtags[1..]
        .iter()
        .all(|sub| (1..=8).contains(&sub.len()) && sub.bytes().all(|b| b.is_ascii_alphanumeric()))
}

pub fn decode_xsd_hex_binary(raw: &str) -> Option<Vec<u8>> {
    let filtered: Vec<u8> = raw.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !filtered.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(filtered.len() / 2);
    for pair in filtered.as_chunks::<2>().0 {
        let hi = hex_val(pair[0])?;
        let lo = hex_val(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

pub fn encode_xsd_hex_binary_upper(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn encode_xsd_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let (chunks, rem) = bytes.as_chunks::<3>();
    for tri in chunks {
        let n = ((tri[0] as u32) << 16) | ((tri[1] as u32) << 8) | (tri[2] as u32);
        out.push(ALPHABET[((n >> 18) & 0x3F) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 0x3F) as usize] as char);
        out.push(ALPHABET[((n >> 6) & 0x3F) as usize] as char);
        out.push(ALPHABET[(n & 0x3F) as usize] as char);
    }
    if rem.len() == 1 {
        let n = (rem[0] as u32) << 16;
        out.push(ALPHABET[((n >> 18) & 0x3F) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 0x3F) as usize] as char);
        out.push_str("==");
    } else if rem.len() == 2 {
        let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
        out.push(ALPHABET[((n >> 18) & 0x3F) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 0x3F) as usize] as char);
        out.push(ALPHABET[((n >> 6) & 0x3F) as usize] as char);
        out.push('=');
    }
    out
}

pub fn decode_xsd_base64(raw: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = raw.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() {
        return Some(Vec::new());
    }
    if !clean.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for (idx, quad) in clean.as_chunks::<4>().0.iter().enumerate() {
        let is_last = idx + 1 == clean.len() / 4;
        let v0 = b64_val(quad[0])?;
        let v1 = b64_val(quad[1])?;
        if quad[2] == b'=' {
            if !is_last || quad[3] != b'=' {
                return None;
            }
            let n = ((v0 as u32) << 18) | ((v1 as u32) << 12);
            out.push(((n >> 16) & 0xFF) as u8);
        } else if quad[3] == b'=' {
            if !is_last {
                return None;
            }
            let v2 = b64_val(quad[2])?;
            let n = ((v0 as u32) << 18) | ((v1 as u32) << 12) | ((v2 as u32) << 6);
            out.push(((n >> 16) & 0xFF) as u8);
            out.push(((n >> 8) & 0xFF) as u8);
        } else {
            let v2 = b64_val(quad[2])?;
            let v3 = b64_val(quad[3])?;
            let n = ((v0 as u32) << 18) | ((v1 as u32) << 12) | ((v2 as u32) << 6) | (v3 as u32);
            out.push(((n >> 16) & 0xFF) as u8);
            out.push(((n >> 8) & 0xFF) as u8);
            out.push((n & 0xFF) as u8);
        }
    }
    Some(out)
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}
