// SPDX-License-Identifier: MIT OR Apache-2.0
//! [MS-DOC] legacy 6.0/95 (`nFib < 0x00C1`) 8-bit SPRM-to-Word97 16-bit SPRM translator and `DOP` parser.

pub fn map_word95_sprm_to_word97(op8: u8) -> Option<u16> {
    match op8 {
        2 => Some(0x4600),
        5 => Some(0x2403),
        7 => Some(0x2405),
        8 => Some(0x2406),
        9 => Some(0x2407),
        15 => Some(0x840E),
        16 => Some(0x840F),
        17 => Some(0x8411),
        20 => Some(0x6412),
        21 => Some(0xA413),
        22 => Some(0xA414),
        24 => Some(0x2416),
        25 => Some(0x2417),
        60 => Some(0x0800),
        65 => Some(0x0801),
        68 => Some(0x6803),
        80 => Some(0x4A30),
        85 => Some(0x0835),
        86 => Some(0x0836),
        87 => Some(0x0837),
        88 => Some(0x0838),
        89 => Some(0x0839),
        90 => Some(0x083A),
        91 => Some(0x083B),
        92 => Some(0x083C),
        93 => Some(0x4A4F),
        94 => Some(0x2A3E),
        98 => Some(0x2A42),
        99 => Some(0x4A43),
        104 => Some(0x2A48),
        117 => Some(0x0855),
        142 => Some(0x3009),
        143 => Some(0x300A),
        144 => Some(0x500B),
        145 => Some(0x900C),
        162 => Some(0x3014),
        164 => Some(0xB01F),
        165 => Some(0xB020),
        166 => Some(0xB021),
        167 => Some(0xB022),
        168 => Some(0x9023),
        169 => Some(0x9024),
        182 => Some(0x5400),
        184 => Some(0x9602),
        185 => Some(0x3403),
        186 => Some(0x3404),
        189 => Some(0x9407),
        190 => Some(0xD608),
        _ => None,
    }
}

pub fn transcode_word95_grpprl_to_word97(grp95: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(grp95.len() * 2);
    let mut pos = 0usize;
    while pos < grp95.len() {
        let op8 = grp95[pos];
        pos += 1;
        let op16 = match map_word95_sprm_to_word97(op8) {
            Some(v) => v,
            None => break,
        };
        let spra = (op16 >> 13) & 0x07;
        let len = match spra {
            0 | 1 => 1usize,
            2 | 4 | 5 => 2,
            3 => 4,
            7 => 3,
            6 => {
                if op16 == 0xD608 {
                    if pos + 2 > grp95.len() {
                        break;
                    }
                    let cb = u16::from_le_bytes([grp95[pos], grp95[pos + 1]]) as usize;
                    if pos + 1 + cb > grp95.len() {
                        break;
                    }
                    out.extend_from_slice(&op16.to_le_bytes());
                    out.extend_from_slice(&grp95[pos..pos + 1 + cb]);
                    pos += 1 + cb;
                    continue;
                } else {
                    if pos >= grp95.len() {
                        break;
                    }
                    let cb = grp95[pos] as usize;
                    if pos + 1 + cb > grp95.len() {
                        break;
                    }
                    out.extend_from_slice(&op16.to_le_bytes());
                    out.extend_from_slice(&grp95[pos..pos + 1 + cb]);
                    pos += 1 + cb;
                    continue;
                }
            }
            _ => 0,
        };
        if pos + len > grp95.len() {
            break;
        }
        out.extend_from_slice(&op16.to_le_bytes());
        out.extend_from_slice(&grp95[pos..pos + len]);
        pos += len;
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordDopSummary {
    pub facing_pages: bool,
    pub widow_control: bool,
    pub track_revisions: bool,
    pub view_kind: u8,
    pub zoom_percent: u16,
    pub default_tab_width_twip: u16,
}

impl Default for WordDopSummary {
    fn default() -> Self {
        Self {
            facing_pages: false,
            widow_control: true,
            track_revisions: false,
            view_kind: 1,
            zoom_percent: 100,
            default_tab_width_twip: 720,
        }
    }
}

pub fn parse_word_dop(dop: &[u8]) -> WordDopSummary {
    let mut out = WordDopSummary::default();
    if dop.len() < 12 {
        return out;
    }
    let flags0 = u16::from_le_bytes([dop[0], dop[1]]);
    out.facing_pages = (flags0 & 0x0001) != 0;
    out.widow_control = (flags0 & 0x0002) != 0;
    let flags6 = u16::from_le_bytes([dop[6], dop[7]]);
    out.track_revisions = (flags6 & 0x0008) != 0;
    let tab_w = u16::from_le_bytes([dop[10], dop[11]]);
    if tab_w >= 20 {
        out.default_tab_width_twip = tab_w;
    }
    if dop.len() >= 66 {
        let view_word = u16::from_le_bytes([dop[64], dop[65]]);
        out.view_kind = (view_word & 0x0007) as u8;
        let pct = (view_word >> 3) & 0x01FF;
        if (10..=500).contains(&pct) {
            out.zoom_percent = pct;
        }
    }
    out
}
