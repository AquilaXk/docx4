// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust civil date/time model and ECMA-376 §17.16.4.1 `\@` date/time format picture parser and formatter.

use std::sync::atomic::{AtomicI64, Ordering};

const HOST_CLOCK_UNSET: i64 = i64::MIN;
static HOST_CLOCK_UNIX_SECS: AtomicI64 = AtomicI64::new(HOST_CLOCK_UNSET);

/// Sets a host-provided Unix epoch timestamp (UTC seconds) for `DATE`/`TIME` field evaluation.
/// On `wasm32-unknown-unknown` (where `SystemTime::now()` panics), hosts call this before layout/render.
pub fn set_host_clock_unix_secs(secs: i64) {
    HOST_CLOCK_UNIX_SECS.store(secs, Ordering::Relaxed);
}

/// Clears any previously injected host clock override.
pub fn clear_host_clock_unix_secs() {
    HOST_CLOCK_UNIX_SECS.store(HOST_CLOCK_UNSET, Ordering::Relaxed);
}

/// Civil calendar date and wall-clock time used for `DATE`, `TIME`, `CREATEDATE`, `SAVEDATE`, and `PRINTDATE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldDateTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Default for FieldDateTime {
    fn default() -> Self {
        Self::now_utc()
    }
}

impl FieldDateTime {
    /// Creates a validated `FieldDateTime`, returning `None` if calendar or clock components are out of bounds.
    pub fn new(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Option<Self> {
        if !(1..=12).contains(&month) || hour >= 24 || minute >= 60 || second >= 60 {
            return None;
        }
        let max_d = days_in_month(year, month);
        if day == 0 || day > max_d {
            return None;
        }
        Some(Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        })
    }

    /// Converts signed Unix epoch seconds (UTC) into a civil `FieldDateTime`.
    pub fn from_unix_secs(secs: i64) -> Self {
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400) as u32;
        let (year, month, day) = civil_from_days(days);
        let hour = (rem / 3600) as u8;
        let minute = ((rem % 3600) / 60) as u8;
        let second = (rem % 60) as u8;
        Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        }
    }

    /// Returns the current system UTC civil date/time (or host-injected clock on `wasm32`).
    pub(crate) fn now_utc() -> Self {
        let override_secs = HOST_CLOCK_UNIX_SECS.load(Ordering::Relaxed);
        if override_secs != HOST_CLOCK_UNSET {
            return Self::from_unix_secs(override_secs);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(1_767_225_600);
        #[cfg(target_arch = "wasm32")]
        let secs = 1_767_225_600i64;
        Self::from_unix_secs(secs)
    }

    /// Parses ISO-8601 strings (`YYYY-MM-DD`, `YYYY-MM-DDTHH:MM:SS`, `YYYY-MM-DD HH:MM:SS`, optional `Z`).
    pub fn parse_iso(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_end_matches('Z').trim_end_matches('z');
        let (date_part, time_part) = match trimmed.find(['T', 't', ' ']) {
            Some(idx) => (&trimmed[..idx], Some(&trimmed[idx + 1..])),
            None => (trimmed, None),
        };
        let mut d_parts = date_part.split('-');
        let year = d_parts.next()?.parse::<i32>().ok()?;
        let month = d_parts.next()?.parse::<u8>().ok()?;
        let day = d_parts.next()?.parse::<u8>().ok()?;
        let (hour, minute, second) = match time_part {
            Some(tp) => parse_iso_time(tp)?,
            None => (0, 0, 0),
        };
        Self::new(year, month, day, hour, minute, second)
    }

    /// Formats the date portion as canonical ISO-8601 `YYYY-MM-DD`.
    pub(crate) fn to_iso_date(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// Formats the full timestamp as canonical ISO-8601 `YYYY-MM-DDTHH:MM:SSZ`.
    pub fn to_iso_datetime(self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// Returns day of week (`0 = Sunday .. 6 = Saturday`).
    pub fn weekday_sun0(self) -> u8 {
        let days = days_from_civil(self.year, self.month, self.day);
        (days + 4).rem_euclid(7) as u8
    }

    /// Returns 12-hour clock hour (`1..=12`) and `is_pm` flag.
    pub const fn hour_12(self) -> (u8, bool) {
        let is_pm = self.hour >= 12;
        let h12 = match self.hour % 12 {
            0 => 12,
            h => h,
        };
        (h12, is_pm)
    }
}

fn parse_iso_time(raw: &str) -> Option<(u8, u8, u8)> {
    let core = raw.split(['.', '+', '-']).next()?;
    let mut parts = core.split(':');
    let hour = parts.next()?.parse::<u8>().ok()?;
    let minute = parts.next()?.parse::<u8>().ok()?;
    let second = parts
        .next()
        .map(|s| s.parse::<u8>().ok())
        .unwrap_or(Some(0))?;
    Some((hour, minute, second))
}

/// Returns `true` when `year` is a Gregorian leap year.
pub const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Returns the number of calendar days in `(year, month)`.
pub const fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn civil_from_days(z_in: i64) -> (i32, u8, u8) {
    let z = z_in + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year as i32, m as u8, d as u8)
}

fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let y = (year as i64) - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u32;
    let m = month as u32;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + (day as u32) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

/// Token in a parsed ECMA-376 `\@` date/time format picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DateTimePictureToken {
    Year4,
    Year2,
    MonthFull,
    MonthAbbr,
    Month2,
    Month1,
    WeekdayFull,
    WeekdayAbbr,
    Day2,
    Day1,
    Hour24Pad,
    Hour24,
    Hour12Pad,
    Hour12,
    Minute2,
    Minute1,
    Second2,
    Second1,
    AmPmUpper,
    AmPmLower,
    ApUpper,
    ApLower,
    Literal(String),
}

/// Parsed OOXML `\@` date/time format picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateTimePicture {
    pub tokens: Vec<DateTimePictureToken>,
}

impl DateTimePicture {
    /// Parses an OOXML `\@` format picture string into an ordered token stream.
    pub fn parse(pattern: &str) -> Self {
        let mut tokens = Vec::new();
        let bytes = pattern.as_bytes();
        let mut i = 0usize;

        while i < bytes.len() {
            if bytes[i] == b'\'' {
                let (lit, next_i) = parse_quoted_literal(pattern, i, '\'');
                tokens.push(DateTimePictureToken::Literal(lit));
                i = next_i;
                continue;
            }
            if let Some((tok, step)) = match_ampm_token(&pattern[i..]) {
                tokens.push(tok);
                i += step;
                continue;
            }
            if let Some((tok, step)) = match_repeat_token(&pattern[i..]) {
                tokens.push(tok);
                i += step;
                continue;
            }
            let ch = pattern[i..].chars().next().unwrap_or(' ');
            push_literal_char(&mut tokens, ch);
            i += ch.len_utf8();
        }

        Self { tokens }
    }

    /// Formats `dt` according to this parsed picture.
    pub fn format(&self, dt: FieldDateTime) -> String {
        let mut out = String::new();
        for tok in &self.tokens {
            append_token(&mut out, tok, dt);
        }
        out
    }
}

/// Convenience helper parsing and formatting an OOXML `\@` date/time picture in one call.
pub fn format_datetime_picture(dt: FieldDateTime, pattern: &str) -> String {
    DateTimePicture::parse(pattern).format(dt)
}

fn parse_quoted_literal(src: &str, start: usize, quote: char) -> (String, usize) {
    let mut out = String::new();
    let mut chars = src[start + quote.len_utf8()..].char_indices().peekable();
    let mut consumed = quote.len_utf8();
    while let Some((off, ch)) = chars.next() {
        consumed = quote.len_utf8() + off + ch.len_utf8();
        if ch == quote {
            if let Some(&(_, nxt)) = chars.peek() {
                if nxt == quote {
                    chars.next();
                    consumed += nxt.len_utf8();
                    out.push(quote);
                    continue;
                }
            }
            break;
        }
        out.push(ch);
    }
    (out, start + consumed)
}

fn match_ampm_token(slice: &str) -> Option<(DateTimePictureToken, usize)> {
    if slice.starts_with("AM/PM") {
        return Some((DateTimePictureToken::AmPmUpper, 5));
    }
    if slice.starts_with("am/pm") {
        return Some((DateTimePictureToken::AmPmLower, 5));
    }
    if slice.len() >= 5 && slice.is_char_boundary(5) && slice[..5].eq_ignore_ascii_case("am/pm") {
        let upper = slice.as_bytes()[0].is_ascii_uppercase();
        return Some((
            if upper {
                DateTimePictureToken::AmPmUpper
            } else {
                DateTimePictureToken::AmPmLower
            },
            5,
        ));
    }
    if slice.starts_with("A/P") {
        return Some((DateTimePictureToken::ApUpper, 3));
    }
    if slice.starts_with("a/p") {
        return Some((DateTimePictureToken::ApLower, 3));
    }
    None
}

fn match_repeat_token(slice: &str) -> Option<(DateTimePictureToken, usize)> {
    let first = *slice.as_bytes().first()?;
    if !matches!(
        first,
        b'y' | b'Y' | b'M' | b'd' | b'D' | b'H' | b'h' | b'm' | b's' | b'S'
    ) {
        return None;
    }
    let run = slice
        .bytes()
        .take_while(|&b| match first {
            b'M' => b == b'M',
            b'm' => b == b'm',
            b'H' => b == b'H',
            b'h' => b == b'h',
            _ => b.eq_ignore_ascii_case(&first),
        })
        .count();

    let tok = match (first, run) {
        (b'y' | b'Y', 3..) => DateTimePictureToken::Year4,
        (b'y' | b'Y', _) => DateTimePictureToken::Year2,
        (b'M', 4..) => DateTimePictureToken::MonthFull,
        (b'M', 3) => DateTimePictureToken::MonthAbbr,
        (b'M', 2) => DateTimePictureToken::Month2,
        (b'M', _) => DateTimePictureToken::Month1,
        (b'd' | b'D', 4..) => DateTimePictureToken::WeekdayFull,
        (b'd' | b'D', 3) => DateTimePictureToken::WeekdayAbbr,
        (b'd' | b'D', 2) => DateTimePictureToken::Day2,
        (b'd' | b'D', _) => DateTimePictureToken::Day1,
        (b'H', 2..) => DateTimePictureToken::Hour24Pad,
        (b'H', _) => DateTimePictureToken::Hour24,
        (b'h', 2..) => DateTimePictureToken::Hour12Pad,
        (b'h', _) => DateTimePictureToken::Hour12,
        (b'm', 2..) => DateTimePictureToken::Minute2,
        (b'm', _) => DateTimePictureToken::Minute1,
        (b's' | b'S', 2..) => DateTimePictureToken::Second2,
        (b's' | b'S', _) => DateTimePictureToken::Second1,
        _ => return None,
    };
    Some((tok, run))
}

fn push_literal_char(tokens: &mut Vec<DateTimePictureToken>, ch: char) {
    if let Some(DateTimePictureToken::Literal(s)) = tokens.last_mut() {
        s.push(ch);
    } else {
        tokens.push(DateTimePictureToken::Literal(ch.to_string()));
    }
}

fn append_token(out: &mut String, tok: &DateTimePictureToken, dt: FieldDateTime) {
    let m_idx = (dt.month.saturating_sub(1) as usize).min(11);
    let w_idx = (dt.weekday_sun0() as usize).min(6);
    let (h12, is_pm) = dt.hour_12();

    match tok {
        DateTimePictureToken::Year4 => out.push_str(&format!("{:04}", dt.year)),
        DateTimePictureToken::Year2 => out.push_str(&format!("{:02}", dt.year.rem_euclid(100))),
        DateTimePictureToken::MonthFull => out.push_str(MONTH_FULL[m_idx]),
        DateTimePictureToken::MonthAbbr => out.push_str(MONTH_ABBR[m_idx]),
        DateTimePictureToken::Month2 => out.push_str(&format!("{:02}", dt.month)),
        DateTimePictureToken::Month1 => out.push_str(&dt.month.to_string()),
        DateTimePictureToken::WeekdayFull => out.push_str(WEEKDAY_FULL[w_idx]),
        DateTimePictureToken::WeekdayAbbr => out.push_str(WEEKDAY_ABBR[w_idx]),
        DateTimePictureToken::Day2 => out.push_str(&format!("{:02}", dt.day)),
        DateTimePictureToken::Day1 => out.push_str(&dt.day.to_string()),
        DateTimePictureToken::Hour24Pad => out.push_str(&format!("{:02}", dt.hour)),
        DateTimePictureToken::Hour24 => out.push_str(&dt.hour.to_string()),
        DateTimePictureToken::Hour12Pad => out.push_str(&format!("{:02}", h12)),
        DateTimePictureToken::Hour12 => out.push_str(&h12.to_string()),
        DateTimePictureToken::Minute2 => out.push_str(&format!("{:02}", dt.minute)),
        DateTimePictureToken::Minute1 => out.push_str(&dt.minute.to_string()),
        DateTimePictureToken::Second2 => out.push_str(&format!("{:02}", dt.second)),
        DateTimePictureToken::Second1 => out.push_str(&dt.second.to_string()),
        DateTimePictureToken::AmPmUpper => out.push_str(if is_pm { "PM" } else { "AM" }),
        DateTimePictureToken::AmPmLower => out.push_str(if is_pm { "pm" } else { "am" }),
        DateTimePictureToken::ApUpper => out.push_str(if is_pm { "P" } else { "A" }),
        DateTimePictureToken::ApLower => out.push_str(if is_pm { "p" } else { "a" }),
        DateTimePictureToken::Literal(s) => out.push_str(s),
    }
}

const MONTH_FULL: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const MONTH_ABBR: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

const WEEKDAY_FULL: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

const WEEKDAY_ABBR: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
