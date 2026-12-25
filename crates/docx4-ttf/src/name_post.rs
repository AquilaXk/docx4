// SPDX-License-Identifier: MIT OR Apache-2.0
//! OpenType `name`, `post` (Format 1.0 / 2.0 / 3.0), and legacy `kern` (Format 0) table parsers.

pub const MAC_STANDARD_GLYPH_NAMES: [&str; 258] = [
    ".notdef",
    ".null",
    "nonmarkingreturn",
    "space",
    "exclam",
    "quotedbl",
    "numbersign",
    "dollar",
    "percent",
    "ampersand",
    "quotesingle",
    "parenleft",
    "parenright",
    "asterisk",
    "plus",
    "comma",
    "hyphen",
    "period",
    "slash",
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "colon",
    "semicolon",
    "less",
    "equal",
    "greater",
    "question",
    "at",
    "A",
    "B",
    "C",
    "D",
    "E",
    "F",
    "G",
    "H",
    "I",
    "J",
    "K",
    "L",
    "M",
    "N",
    "O",
    "P",
    "Q",
    "R",
    "S",
    "T",
    "U",
    "V",
    "W",
    "X",
    "Y",
    "Z",
    "bracketleft",
    "backslash",
    "bracketright",
    "asciicircum",
    "underscore",
    "grave",
    "a",
    "b",
    "c",
    "d",
    "e",
    "f",
    "g",
    "h",
    "i",
    "j",
    "k",
    "l",
    "m",
    "n",
    "o",
    "p",
    "q",
    "r",
    "s",
    "t",
    "u",
    "v",
    "w",
    "x",
    "y",
    "z",
    "braceleft",
    "bar",
    "braceright",
    "asciitilde",
    "Adieresis",
    "Aring",
    "Ccedilla",
    "Eacute",
    "Ntilde",
    "Odieresis",
    "Udieresis",
    "aacute",
    "agrave",
    "acircumflex",
    "adieresis",
    "atilde",
    "aring",
    "ccedilla",
    "eacute",
    "egrave",
    "ecircumflex",
    "edieresis",
    "iacute",
    "igrave",
    "icircumflex",
    "idieresis",
    "ntilde",
    "oacute",
    "ograve",
    "ocircumflex",
    "odieresis",
    "otilde",
    "uacute",
    "ugrave",
    "ucircumflex",
    "udieresis",
    "dagger",
    "degree",
    "cent",
    "sterling",
    "section",
    "bullet",
    "paragraph",
    "germandbls",
    "registered",
    "copyright",
    "trademark",
    "acute",
    "dieresis",
    "notequal",
    "AE",
    "Oslash",
    "infinity",
    "plusminus",
    "lessequal",
    "greaterequal",
    "yen",
    "mu",
    "partialdiff",
    "summation",
    "product",
    "pi",
    "integral",
    "ordfeminine",
    "ordmasculine",
    "Omega",
    "ae",
    "oslash",
    "questiondown",
    "exclamdown",
    "logicalnot",
    "radical",
    "florin",
    "approxequal",
    "Delta",
    "guillemotleft",
    "guillemotright",
    "ellipsis",
    "nonbreakingspace",
    "Agrave",
    "Atilde",
    "Otilde",
    "OE",
    "oe",
    "endash",
    "emdash",
    "quotedblleft",
    "quotedblright",
    "quoteleft",
    "quoteright",
    "divide",
    "lozenge",
    "ydieresis",
    "Ydieresis",
    "fraction",
    "currency",
    "guilsinglleft",
    "guilsinglright",
    "fi",
    "fl",
    "daggerdbl",
    "periodcentered",
    "quotesinglbase",
    "quotedblbase",
    "perthousand",
    "Acircumflex",
    "Ecircumflex",
    "Aacute",
    "Edieresis",
    "Egrave",
    "Iacute",
    "Icircumflex",
    "Idieresis",
    "Igrave",
    "Oacute",
    "Ocircumflex",
    "apple",
    "Ograve",
    "Uacute",
    "Ucircumflex",
    "Ugrave",
    "dotlessi",
    "circumflex",
    "tilde",
    "macron",
    "breve",
    "dotaccent",
    "ring",
    "cedilla",
    "hungarumlaut",
    "ogonek",
    "caron",
    "Lslash",
    "lslash",
    "Scaron",
    "scaron",
    "Zcaron",
    "zcaron",
    "brokenbar",
    "Eth",
    "eth",
    "Yacute",
    "yacute",
    "Thorn",
    "thorn",
    "minus",
    "multiply",
    "onesuperior",
    "twosuperior",
    "threesuperior",
    "onehalf",
    "onequarter",
    "threequarters",
    "franc",
    "Gbreve",
    "gbreve",
    "Idotaccent",
    "Scedilla",
    "scedilla",
    "Cacute",
    "cacute",
    "Ccaron",
    "ccaron",
    "dcroat",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameRecordEntry {
    pub platform_id: u16,
    pub encoding_id: u16,
    pub language_id: u16,
    pub name_id: u16,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NameTable {
    pub entries: Vec<NameRecordEntry>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PostTable {
    pub format_fixed: u32,
    pub italic_angle_deg: f32,
    pub underline_position: i16,
    pub underline_thickness: i16,
    pub is_fixed_pitch: bool,
    pub glyph_names: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegacyKernTable {
    pub pairs: Vec<(u32, i16)>,
}

fn r_u16(b: &[u8], off: usize) -> Option<u16> {
    if off + 2 <= b.len() {
        Some(u16::from_be_bytes([b[off], b[off + 1]]))
    } else {
        None
    }
}

fn r_i16(b: &[u8], off: usize) -> Option<i16> {
    r_u16(b, off).map(|v| v as i16)
}

fn r_u32(b: &[u8], off: usize) -> Option<u32> {
    if off + 4 <= b.len() {
        Some(u32::from_be_bytes([
            b[off],
            b[off + 1],
            b[off + 2],
            b[off + 3],
        ]))
    } else {
        None
    }
}

impl NameTable {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let count = r_u16(data, 2)? as usize;
        let string_offset = r_u16(data, 4)? as usize;
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let rec = 6 + i * 12;
            let platform_id = r_u16(data, rec)?;
            let encoding_id = r_u16(data, rec + 2)?;
            let language_id = r_u16(data, rec + 4)?;
            let name_id = r_u16(data, rec + 6)?;
            let len = r_u16(data, rec + 8)? as usize;
            let off = r_u16(data, rec + 10)? as usize;
            let start = string_offset + off;
            if start + len > data.len() {
                continue;
            }
            let raw = &data[start..start + len];
            let text = if platform_id == 0 || platform_id == 3 {
                let mut u16s = Vec::with_capacity(raw.len() / 2);
                let mut k = 0;
                while k + 1 < raw.len() {
                    u16s.push(u16::from_be_bytes([raw[k], raw[k + 1]]));
                    k += 2;
                }
                String::from_utf16_lossy(&u16s)
            } else {
                raw.iter().map(|&b| b as char).collect()
            };
            entries.push(NameRecordEntry {
                platform_id,
                encoding_id,
                language_id,
                name_id,
                text,
            });
        }
        Some(Self { entries })
    }

    pub fn lookup_best(&self, name_id: u16) -> Option<&str> {
        if let Some(win_en) = self
            .entries
            .iter()
            .find(|e| e.name_id == name_id && e.platform_id == 3 && e.language_id == 0x0409)
        {
            return Some(&win_en.text);
        }
        if let Some(win_any) = self
            .entries
            .iter()
            .find(|e| e.name_id == name_id && (e.platform_id == 3 || e.platform_id == 0))
        {
            return Some(&win_any.text);
        }
        self.entries
            .iter()
            .find(|e| e.name_id == name_id)
            .map(|e| e.text.as_str())
    }

    pub fn family_name(&self) -> Option<&str> {
        self.lookup_best(16).or_else(|| self.lookup_best(1))
    }

    pub fn subfamily_name(&self) -> Option<&str> {
        self.lookup_best(17).or_else(|| self.lookup_best(2))
    }

    pub fn postscript_name(&self) -> Option<&str> {
        self.lookup_best(6)
    }
}

impl PostTable {
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.len() < 32 {
            return None;
        }
        let format_fixed = r_u32(data, 0)?;
        let italic_raw = r_u32(data, 4)? as i32;
        let italic_angle_deg = (italic_raw as f32) / 65536.0;
        let underline_position = r_i16(data, 8)?;
        let underline_thickness = r_i16(data, 10)?;
        let is_fixed_pitch = r_u32(data, 12)? != 0;
        let mut glyph_names = Vec::new();

        if format_fixed == 0x0001_0000 {
            glyph_names = MAC_STANDARD_GLYPH_NAMES
                .iter()
                .map(|s| (*s).to_string())
                .collect();
        } else if format_fixed == 0x0002_0000 && data.len() >= 34 {
            let num_glyphs = r_u16(data, 32)? as usize;
            let mut indices = Vec::with_capacity(num_glyphs);
            let mut pos = 34usize;
            for _ in 0..num_glyphs {
                indices.push(r_u16(data, pos)? as usize);
                pos += 2;
            }
            let mut custom_names = Vec::new();
            while pos < data.len() {
                let slen = data[pos] as usize;
                pos += 1;
                if pos + slen > data.len() {
                    break;
                }
                let s: String = data[pos..pos + slen].iter().map(|&b| b as char).collect();
                custom_names.push(s);
                pos += slen;
            }
            glyph_names.reserve(num_glyphs);
            for idx in indices {
                if idx < 258 {
                    glyph_names.push(MAC_STANDARD_GLYPH_NAMES[idx].to_string());
                } else {
                    let cidx = idx - 258;
                    glyph_names.push(
                        custom_names
                            .get(cidx)
                            .cloned()
                            .unwrap_or_else(|| format!("gid{}", idx)),
                    );
                }
            }
        }

        Some(Self {
            format_fixed,
            italic_angle_deg,
            underline_position,
            underline_thickness,
            is_fixed_pitch,
            glyph_names,
        })
    }

    pub fn glyph_name(&self, gid: u16) -> Option<&str> {
        self.glyph_names.get(gid as usize).map(|s| s.as_str())
    }
}

impl LegacyKernTable {
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.len() < 4 {
            return None;
        }
        let version = r_u16(data, 0)?;
        let (n_tables, mut off) = if version == 0 {
            (r_u16(data, 2)? as usize, 4usize)
        } else {
            (r_u32(data, 4)? as usize, 8usize)
        };
        let mut pairs = Vec::new();
        for _ in 0..n_tables {
            if off + 6 > data.len() {
                break;
            }
            let sub_len = r_u16(data, off + 2)? as usize;
            let coverage = r_u16(data, off + 4)?;
            let format = coverage >> 8;
            let horizontal = (coverage & 0x0001) != 0;
            if format == 0 && horizontal && off + 14 <= data.len() {
                let n_pairs = r_u16(data, off + 6)? as usize;
                let mut p_off = off + 14;
                for _ in 0..n_pairs {
                    if p_off + 6 > data.len() {
                        break;
                    }
                    let left = r_u16(data, p_off)? as u32;
                    let right = r_u16(data, p_off + 2)? as u32;
                    let val = r_i16(data, p_off + 4)?;
                    pairs.push(((left << 16) | right, val));
                    p_off += 6;
                }
            }
            if sub_len == 0 {
                break;
            }
            off += sub_len;
        }
        pairs.sort_by_key(|p| p.0);
        pairs.dedup_by_key(|p| p.0);
        Some(Self { pairs })
    }

    pub fn lookup_pair(&self, left: u16, right: u16) -> i16 {
        let key = ((left as u32) << 16) | (right as u32);
        match self.pairs.binary_search_by_key(&key, |p| p.0) {
            Ok(i) => self.pairs[i].1,
            Err(_) => 0,
        }
    }
}
