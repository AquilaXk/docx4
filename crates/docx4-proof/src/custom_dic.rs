// SPDX-License-Identifier: MIT OR Apache-2.0
//! Microsoft Office `CUSTOM.DIC` user dictionary reader & writer (UTF-16LE BOM, UTF-16BE, UTF-8 BOM,
//! plain UTF-8, `#LID <lcid>` language sections, exact-case & case-insensitive lookup).

use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CustomDictionary {
    pub global_words: BTreeSet<String>,
    pub global_lower: BTreeSet<String>,
    pub lid_words: BTreeMap<u16, BTreeSet<String>>,
    pub ignored_session_words: BTreeSet<String>,
}

impl CustomDictionary {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn parse_bytes(bytes: &[u8]) -> Self {
        let decoded = if bytes.starts_with(&[0xFF, 0xFE]) {
            let mut u16s = Vec::with_capacity((bytes.len() - 2) / 2);
            let mut i = 2usize;
            while i + 1 < bytes.len() {
                u16s.push(u16::from_le_bytes([bytes[i], bytes[i + 1]]));
                i += 2;
            }
            String::from_utf16_lossy(&u16s)
        } else if bytes.starts_with(&[0xFE, 0xFF]) {
            let mut u16s = Vec::with_capacity((bytes.len() - 2) / 2);
            let mut i = 2usize;
            while i + 1 < bytes.len() {
                u16s.push(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
                i += 2;
            }
            String::from_utf16_lossy(&u16s)
        } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            String::from_utf8_lossy(&bytes[3..]).into_owned()
        } else {
            String::from_utf8_lossy(bytes).into_owned()
        };

        let mut dic = Self::new();
        let mut active_lid: Option<u16> = None;
        for raw in decoded.lines() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix("#LID") {
                active_lid = rest.trim().parse::<u16>().ok().filter(|&v| v != 0);
                continue;
            }
            if line.starts_with('#') {
                continue;
            }
            match active_lid {
                Some(lid) => {
                    dic.add_word_for_lid(lid, line);
                }
                None => {
                    dic.add_word(line);
                }
            }
        }
        dic
    }

    pub fn add_word(&mut self, word: &str) {
        let w = word.trim();
        if !w.is_empty() {
            self.global_lower.insert(w.to_lowercase());
            self.global_words.insert(w.to_string());
        }
    }

    pub fn add_word_for_lid(&mut self, lid: u16, word: &str) {
        let w = word.trim();
        if !w.is_empty() {
            self.lid_words
                .entry(lid)
                .or_default()
                .insert(w.to_lowercase());
        }
    }

    pub fn ignore_all(&mut self, word: &str) {
        let w = word.trim();
        if !w.is_empty() {
            self.ignored_session_words.insert(w.to_lowercase());
        }
    }

    pub fn contains(&self, word: &str, lid: Option<u16>) -> bool {
        let low = word.trim().to_lowercase();
        if self.global_lower.contains(&low) || self.ignored_session_words.contains(&low) {
            return true;
        }
        if let Some(l) = lid {
            if let Some(set) = self.lid_words.get(&l) {
                if set.contains(&low) {
                    return true;
                }
            }
        }
        false
    }

    pub fn serialize_utf16le_with_bom(&self) -> Vec<u8> {
        let mut text = String::new();
        for w in &self.global_words {
            text.push_str(w);
            text.push_str("\r\n");
        }
        for (&lid, set) in &self.lid_words {
            text.push_str(&format!("#LID {}\r\n", lid));
            for w in set {
                text.push_str(w);
                text.push_str("\r\n");
            }
        }
        let mut out = Vec::with_capacity(2 + text.len() * 2);
        out.extend_from_slice(&[0xFF, 0xFE]);
        for u in text.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out
    }
}
