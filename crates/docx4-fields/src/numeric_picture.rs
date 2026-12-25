// SPDX-License-Identifier: MIT OR Apache-2.0
//! ECMA-376 Part 1 §17.16.4.2 `\#` numeric format picture parser and formatter.

/// Placeholder token inside a single numeric picture section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumericSlot {
    ZeroDigit,
    OptionalDigit,
    TruncatingDigit,
    GroupSeparator,
    DecimalPoint,
    SignMinus,
    SignPlus,
    Literal(String),
}

/// Parsed single section (`positive`, `negative`, or `zero`) of a `\#` numeric picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumericPictureSection {
    pub slots: Vec<NumericSlot>,
    pub has_grouping: bool,
    pub has_decimal: bool,
    pub frac_digits: usize,
    pub int_zero_digits: usize,
    pub int_total_digits: usize,
    pub has_explicit_sign: bool,
    pub has_percent: bool,
}

/// Multi-section numeric picture (`positive;negative;zero`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumericPicture {
    pub positive: NumericPictureSection,
    pub negative: Option<NumericPictureSection>,
    pub zero: Option<NumericPictureSection>,
}

impl NumericPicture {
    /// Parses an OOXML `\#` numeric picture string supporting 1, 2, or 3 `;`-delimited sections.
    pub fn parse(raw: &str) -> Self {
        let parts = split_sections(raw.trim());
        let positive = parse_section(parts.first().map(String::as_str).unwrap_or("0"));
        let negative = parts.get(1).map(|s| parse_section(s));
        let zero = parts.get(2).map(|s| parse_section(s));
        Self {
            positive,
            negative,
            zero,
        }
    }

    /// Formats a floating-point value according to the parsed `\#` numeric picture.
    pub fn format(&self, value: f64) -> String {
        if !value.is_finite() {
            return "!Number Overflow".to_string();
        }
        let is_zero = value.abs() < 1e-12;
        let is_negative = value < 0.0 && !is_zero;

        if is_zero {
            if let Some(zero_sec) = &self.zero {
                return format_with_section(0.0, false, zero_sec, false);
            }
            return format_with_section(0.0, false, &self.positive, false);
        }

        if is_negative {
            if let Some(neg_sec) = &self.negative {
                return format_with_section(value.abs(), true, neg_sec, false);
            }
            return format_with_section(value.abs(), true, &self.positive, true);
        }

        format_with_section(value, false, &self.positive, false)
    }
}

/// Convenience helper parsing and formatting a `\#` numeric picture in one call.
pub fn format_numeric_picture(value: f64, picture: &str) -> String {
    NumericPicture::parse(picture).format(value)
}

fn split_sections(raw: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    for ch in raw.chars() {
        match ch {
            '\'' if !in_double => {
                in_single = !in_single;
                cur.push(ch);
            }
            '"' if !in_single => {
                in_double = !in_double;
                cur.push(ch);
            }
            ';' if !in_single && !in_double && parts.len() < 2 => {
                parts.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
    }
    parts.push(cur);
    parts
}

fn parse_section(sec: &str) -> NumericPictureSection {
    let mut out = NumericPictureSection {
        slots: Vec::new(),
        has_grouping: false,
        has_decimal: false,
        frac_digits: 0,
        int_zero_digits: 0,
        int_total_digits: 0,
        has_explicit_sign: false,
        has_percent: false,
    };
    let mut chars = sec.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\'' || ch == '"' {
            let lit = read_quoted_literal(&mut chars, ch);
            out.has_percent |= lit.contains('%');
            out.slots.push(NumericSlot::Literal(lit));
        } else {
            push_section_char(&mut out, ch);
        }
    }
    out
}

fn push_section_char(out: &mut NumericPictureSection, ch: char) {
    match ch {
        '0' | '#' | 'x' | 'X' => push_digit_slot(out, ch),
        ',' if !out.has_decimal => {
            out.has_grouping = true;
            out.slots.push(NumericSlot::GroupSeparator);
        }
        '.' if !out.has_decimal => {
            out.has_decimal = true;
            out.slots.push(NumericSlot::DecimalPoint);
        }
        '-' | '+' => {
            out.has_explicit_sign = true;
            out.slots.push(if ch == '-' {
                NumericSlot::SignMinus
            } else {
                NumericSlot::SignPlus
            });
        }
        '%' => {
            out.has_percent = true;
            push_lit(&mut out.slots, '%');
        }
        other => push_lit(&mut out.slots, other),
    }
}

fn push_digit_slot(out: &mut NumericPictureSection, ch: char) {
    let slot = match ch {
        '0' => NumericSlot::ZeroDigit,
        '#' => NumericSlot::OptionalDigit,
        _ => NumericSlot::TruncatingDigit,
    };
    out.slots.push(slot);
    if out.has_decimal {
        out.frac_digits += 1;
    } else {
        if ch == '0' {
            out.int_zero_digits += 1;
        }
        out.int_total_digits += 1;
    }
}

fn read_quoted_literal(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    quote: char,
) -> String {
    let mut lit = String::new();
    while let Some(c) = chars.next() {
        if c == quote {
            if chars.peek().copied() == Some(quote) {
                chars.next();
                lit.push(quote);
                continue;
            }
            break;
        }
        lit.push(c);
    }
    lit
}

fn push_lit(slots: &mut Vec<NumericSlot>, ch: char) {
    if let Some(NumericSlot::Literal(s)) = slots.last_mut() {
        s.push(ch);
    } else {
        slots.push(NumericSlot::Literal(ch.to_string()));
    }
}

fn format_with_section(
    abs_val: f64,
    is_negative: bool,
    sec: &NumericPictureSection,
    prepend_default_minus: bool,
) -> String {
    let has_digit_slots = sec.int_total_digits > 0 || sec.frac_digits > 0;
    if !has_digit_slots {
        return render_literal_only_section(sec, is_negative);
    }

    let (int_digits, frac_digits) = round_decimal_parts(abs_val, sec.frac_digits);
    let formatted_int = build_integer_part(&int_digits, sec);
    let formatted_frac = build_fraction_part(&frac_digits, sec);

    let mut out = String::new();
    if is_negative && prepend_default_minus && !sec.has_explicit_sign {
        out.push('-');
    }
    emit_assembled_section(&mut out, sec, &formatted_int, &formatted_frac, is_negative);
    out
}

fn render_literal_only_section(sec: &NumericPictureSection, is_negative: bool) -> String {
    let mut out = String::new();
    for slot in &sec.slots {
        match slot {
            NumericSlot::Literal(s) => out.push_str(s),
            NumericSlot::SignMinus => {
                if is_negative {
                    out.push('-');
                }
            }
            NumericSlot::SignPlus => out.push(if is_negative { '-' } else { '+' }),
            _ => {}
        }
    }
    out
}

fn round_decimal_parts(abs_val: f64, frac_places: usize) -> (Vec<u8>, Vec<u8>) {
    let capped_places = frac_places.min(12);
    let scale = 10f64.powi(capped_places as i32);
    let rounded_scaled = (abs_val * scale + 0.5).floor();
    let total_str = format!("{:.0}", rounded_scaled);
    let mut digits: Vec<u8> = total_str
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| b - b'0')
        .collect();

    if digits.len() <= capped_places {
        let pad = capped_places - digits.len() + 1;
        let mut padded = vec![0u8; pad];
        padded.extend(digits);
        digits = padded;
    }

    let split_idx = digits.len() - capped_places;
    let frac = digits.split_off(split_idx);
    let int_part = trim_leading_zeros(digits);
    (int_part, frac)
}

fn trim_leading_zeros(digits: Vec<u8>) -> Vec<u8> {
    let first_nz = digits.iter().position(|&d| d != 0);
    match first_nz {
        Some(idx) => digits[idx..].to_vec(),
        None => vec![0],
    }
}

fn build_integer_part(int_digits: &[u8], sec: &NumericPictureSection) -> String {
    let is_zero = int_digits.len() == 1 && int_digits[0] == 0;
    let raw_digits: Vec<char> = if is_zero && sec.int_zero_digits == 0 {
        Vec::new()
    } else {
        let pad_len = sec.int_zero_digits.saturating_sub(int_digits.len());
        let mut chars = vec!['0'; pad_len];
        for &d in int_digits {
            chars.push((b'0' + d) as char);
        }
        chars
    };

    if !sec.has_grouping || raw_digits.len() <= 3 {
        return raw_digits.into_iter().collect();
    }

    let mut grouped = String::with_capacity(raw_digits.len() + raw_digits.len() / 3);
    let len = raw_digits.len();
    for (idx, ch) in raw_digits.into_iter().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    grouped
}

fn build_fraction_part(frac_digits: &[u8], sec: &NumericPictureSection) -> String {
    if !sec.has_decimal || sec.frac_digits == 0 {
        return String::new();
    }
    let mut frac_slots = Vec::new();
    let mut after_dot = false;
    for slot in &sec.slots {
        if matches!(slot, NumericSlot::DecimalPoint) {
            after_dot = true;
            continue;
        }
        if after_dot {
            match slot {
                NumericSlot::ZeroDigit
                | NumericSlot::OptionalDigit
                | NumericSlot::TruncatingDigit => frac_slots.push(slot),
                _ => {}
            }
        }
    }

    let mut last_kept = 0usize;
    for (i, slot) in frac_slots.iter().enumerate() {
        let d = frac_digits.get(i).copied().unwrap_or(0);
        if matches!(slot, NumericSlot::ZeroDigit) || d != 0 {
            last_kept = i + 1;
        }
    }

    let mut out = String::with_capacity(last_kept);
    for i in 0..last_kept {
        let d = frac_digits.get(i).copied().unwrap_or(0);
        out.push((b'0' + d) as char);
    }
    out
}

fn emit_assembled_section(
    out: &mut String,
    sec: &NumericPictureSection,
    formatted_int: &str,
    formatted_frac: &str,
    is_negative: bool,
) {
    let mut emitted_int = false;
    let mut emitted_frac = false;
    let mut in_frac = false;
    let is_zero = formatted_int.bytes().all(|b| b == b'0' || b == b',')
        && formatted_frac.bytes().all(|b| b == b'0');

    for slot in &sec.slots {
        match slot {
            NumericSlot::Literal(s) => out.push_str(s),
            NumericSlot::SignMinus if is_negative => out.push('-'),
            NumericSlot::SignPlus if is_negative => out.push('-'),
            NumericSlot::SignPlus if !is_zero => out.push('+'),
            NumericSlot::DecimalPoint => {
                in_frac = true;
                emit_once(out, formatted_int, &mut emitted_int);
                if !formatted_frac.is_empty() {
                    out.push('.');
                    emit_once(out, formatted_frac, &mut emitted_frac);
                }
            }
            NumericSlot::ZeroDigit
            | NumericSlot::OptionalDigit
            | NumericSlot::TruncatingDigit
            | NumericSlot::GroupSeparator => {
                if !in_frac {
                    emit_once(out, formatted_int, &mut emitted_int);
                } else {
                    emit_once(out, formatted_frac, &mut emitted_frac);
                }
            }
            NumericSlot::SignMinus | NumericSlot::SignPlus => {}
        }
    }
}

fn emit_once(out: &mut String, text: &str, emitted: &mut bool) {
    if !*emitted {
        out.push_str(text);
        *emitted = true;
    }
}
