// SPDX-License-Identifier: MIT OR Apache-2.0
//! `[MS-DOC]` File Information Block (`FibBase`, `FibRgW97`, `FibRgLw97`, `FibRgFcLcb97`, and [MS-DOC] legacy 6.0/95 FIB).

/// Offset and byte length pair pointing into the CFBF table stream (or `WordDocument` in [MS-DOC] legacy 6/95).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FcLcb {
    pub fc: u32,
    pub lcb: u32,
}

impl FcLcb {
    /// Returns true if the table entry has a non-zero byte length.
    pub(crate) fn is_present(self) -> bool {
        self.lcb > 0
    }

    /// Safely slices `table_stream` if the `(fc, lcb)` range lies strictly within bounds.
    pub fn slice(self, table_stream: &[u8]) -> Option<&[u8]> {
        if self.lcb == 0 {
            return None;
        }
        let start = self.fc as usize;
        let end = start.checked_add(self.lcb as usize)?;
        if end <= table_stream.len() {
            Some(&table_stream[start..end])
        } else {
            None
        }
    }
}

/// Fixed 32-byte `[MS-DOC]` `FibBase` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FibBase {
    pub w_ident: u16,
    pub n_fib: u16,
    pub lid: u16,
    pub pn_next: u16,
    pub is_dot_template: bool,
    pub is_glsy_only: bool,
    pub is_complex_fast_saved: bool,
    pub has_pictures: bool,
    pub is_encrypted: bool,
    pub use_1table: bool,
    pub is_read_only_recommended: bool,
    pub is_write_reservation: bool,
    pub is_ext_char: bool,
    pub is_load_override: bool,
    pub is_far_east: bool,
    pub is_xor_obfuscated: bool,
    pub n_fib_back: u16,
    pub l_key: u32,
    pub envr: u8,
    pub is_mac: bool,
    pub fc_min_legacy: u32,
    pub fc_mac_legacy: u32,
}

/// Subdocument character-position counts from `FibRgLw97`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubdocCpCounts {
    pub cb_mac: u32,
    pub ccp_text: u32,
    pub ccp_ftn: u32,
    pub ccp_hdd: u32,
    pub ccp_mcr: u32,
    pub ccp_atn: u32,
    pub ccp_edn: u32,
    pub ccp_txbx: u32,
    pub ccp_hdr_txbx: u32,
}

impl SubdocCpCounts {
    /// Returns the saturated sum of character positions across all stories.
    pub fn total_cps(&self) -> u32 {
        self.ccp_text
            .saturating_add(self.ccp_ftn)
            .saturating_add(self.ccp_hdd)
            .saturating_add(self.ccp_mcr)
            .saturating_add(self.ccp_atn)
            .saturating_add(self.ccp_edn)
            .saturating_add(self.ccp_txbx)
            .saturating_add(self.ccp_hdr_txbx)
    }
}

/// Spec-aligned `[MS-DOC]` 2.5.6 `FibRgFcLcb97` offset/length directory (pairs 0..=92).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FibRgFcLcb97 {
    pub stshf_orig: FcLcb,
    pub stshf: FcLcb,
    pub plcffnd_ref: FcLcb,
    pub plcffnd_txt: FcLcb,
    pub plcfand_ref: FcLcb,
    pub plcfand_txt: FcLcb,
    pub plcfsed: FcLcb,
    pub plcpad: FcLcb,
    pub plcfphe: FcLcb,
    pub sttbf_glsy: FcLcb,
    pub plcf_glsy: FcLcb,
    pub plcfhdd: FcLcb,
    pub plcfbte_chpx: FcLcb,
    pub plcfbte_papx: FcLcb,
    pub plcfsea: FcLcb,
    pub sttbf_ffn: FcLcb,
    pub plcffld_mom: FcLcb,
    pub plcffld_hdr: FcLcb,
    pub plcffld_ftn: FcLcb,
    pub plcffld_atn: FcLcb,
    pub plcffld_mcr: FcLcb,
    pub sttbf_bkmk: FcLcb,
    pub plcfbkf: FcLcb,
    pub plcfbkl: FcLcb,
    pub cmds: FcLcb,
    pub plcmcr: FcLcb,
    pub sttbf_mcr: FcLcb,
    pub pr_drvr: FcLcb,
    pub pr_env_port: FcLcb,
    pub pr_env_land: FcLcb,
    pub wss: FcLcb,
    pub dop: FcLcb,
    pub sttbf_assoc: FcLcb,
    pub clx: FcLcb,
    pub plcfpgd_ftn: FcLcb,
    pub autosave_source: FcLcb,
    pub grp_xst_atn_owners: FcLcb,
    pub sttbf_atn_bkmk: FcLcb,
    pub plcdoa_mom: FcLcb,
    pub plcdoa_hdr: FcLcb,
    pub plcfspa_mom: FcLcb,
    pub plcfspa_hdr: FcLcb,
    pub plcfatn_bkf: FcLcb,
    pub plcfatn_bkl: FcLcb,
    pub pms: FcLcb,
    pub form_fld_sttbs: FcLcb,
    pub plcfend_ref: FcLcb,
    pub plcfend_txt: FcLcb,
    pub plcffld_edn: FcLcb,
    pub plcfpgd_edn: FcLcb,
    pub dgg_info: FcLcb,
    pub sttbf_rmark: FcLcb,
    pub sttbf_caption: FcLcb,
    pub sttbf_auto_caption: FcLcb,
    pub plcfwkb: FcLcb,
    pub plcfspl: FcLcb,
    pub plcftxbx_txt: FcLcb,
    pub plcffld_txbx: FcLcb,
    pub plcfhdr_txbx_txt: FcLcb,
    pub plcffld_hdr_txbx: FcLcb,
    pub stw_user: FcLcb,
    pub sttb_ttmbd: FcLcb,
    pub cookie_data: FcLcb,
    pub pgd_mother_old: FcLcb,
    pub bkd_mother_old: FcLcb,
    pub pgd_ftn_old: FcLcb,
    pub bkd_ftn_old: FcLcb,
    pub pgd_edn_old: FcLcb,
    pub bkd_edn_old: FcLcb,
    pub sttbf_intl_fld: FcLcb,
    pub route_slip: FcLcb,
    pub sttb_saved_by: FcLcb,
    pub sttb_fnm: FcLcb,
    pub plf_lst: FcLcb,
    pub plf_lfo: FcLcb,
    pub plcftxbx_bkd: FcLcb,
    pub plcftxbx_hdr_bkd: FcLcb,
    pub doc_undo_word9: FcLcb,
    pub rgb_use: FcLcb,
    pub usp: FcLcb,
    pub uskf: FcLcb,
    pub plcupc_rgb_use: FcLcb,
    pub plcupc_usp: FcLcb,
    pub sttb_glsy_style: FcLcb,
    pub plgosl: FcLcb,
    pub plcocx: FcLcb,
    pub plcfbte_lvc: FcLcb,
    pub dw_low_date_time: FcLcb,
    pub dw_high_date_time: FcLcb,
    pub plcf_lvc_pre10: FcLcb,
    pub plcf_asumy: FcLcb,
    pub plcf_gram: FcLcb,
    pub sttb_list_names: FcLcb,
    pub sttbf_ussr: FcLcb,
}

/// Complete parsed `[MS-DOC]` File Information Block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordFib {
    pub base: FibBase,
    pub lid_fe: u16,
    pub cp_counts: SubdocCpCounts,
    pub fc_lcb: FibRgFcLcb97,
    pub n_fib_new: u16,
}

/// Error returned when parsing a [MS-DOC] File Information Block fails.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FibError {
    TruncatedFib,
    UnsupportedIdent(u16),
}

impl std::fmt::Display for FibError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TruncatedFib => write!(f, "truncated [MS-DOC] File Information Block (FIB)"),
            Self::UnsupportedIdent(id) => {
                write!(f, "unsupported [MS-DOC] FIB identifier 0x{:04X}", id)
            }
        }
    }
}

impl std::error::Error for FibError {}

fn r_u16(b: &[u8], off: usize) -> Result<u16, FibError> {
    if off + 2 <= b.len() {
        Ok(u16::from_le_bytes([b[off], b[off + 1]]))
    } else {
        Err(FibError::TruncatedFib)
    }
}

fn r_u32(b: &[u8], off: usize) -> Result<u32, FibError> {
    if off + 4 <= b.len() {
        Ok(u32::from_le_bytes([
            b[off],
            b[off + 1],
            b[off + 2],
            b[off + 3],
        ]))
    } else {
        Err(FibError::TruncatedFib)
    }
}

fn read_pair_at_offset(buf: &[u8], off: usize) -> FcLcb {
    if off + 8 <= buf.len() {
        FcLcb {
            fc: u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]),
            lcb: u32::from_le_bytes([buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7]]),
        }
    } else {
        FcLcb::default()
    }
}

fn parse_fib_base(word_doc_stream: &[u8]) -> Result<FibBase, FibError> {
    if word_doc_stream.len() < 68 {
        return Err(FibError::TruncatedFib);
    }
    let w_ident = r_u16(word_doc_stream, 0)?;
    if !matches!(w_ident, 0xA5EC | 0xA5DC | 0xA697 | 0xA699) {
        return Err(FibError::UnsupportedIdent(w_ident));
    }
    let n_fib = r_u16(word_doc_stream, 2)?;
    let lid = r_u16(word_doc_stream, 6)?;
    let pn_next = r_u16(word_doc_stream, 8)?;
    let flags_a = r_u16(word_doc_stream, 10)?;
    let n_fib_back = r_u16(word_doc_stream, 12)?;
    let l_key = r_u32(word_doc_stream, 14)?;
    let envr = word_doc_stream[18];
    let flags_b = word_doc_stream[19];
    let fc_min_legacy = r_u32(word_doc_stream, 24)?;
    let fc_mac_legacy = r_u32(word_doc_stream, 28)?;

    Ok(FibBase {
        w_ident,
        n_fib,
        lid,
        pn_next,
        is_dot_template: (flags_a & 0x0001) != 0,
        is_glsy_only: (flags_a & 0x0002) != 0,
        is_complex_fast_saved: (flags_a & 0x0004) != 0,
        has_pictures: (flags_a & 0x0008) != 0,
        is_encrypted: (flags_a & 0x0100) != 0,
        use_1table: (flags_a & 0x0200) != 0,
        is_read_only_recommended: (flags_a & 0x0400) != 0,
        is_write_reservation: (flags_a & 0x0800) != 0,
        is_ext_char: (flags_a & 0x1000) != 0,
        is_load_override: (flags_a & 0x2000) != 0,
        is_far_east: (flags_a & 0x4000) != 0,
        is_xor_obfuscated: (flags_a & 0x8000) != 0,
        n_fib_back,
        l_key,
        envr,
        is_mac: (flags_b & 0x01) != 0,
        fc_min_legacy,
        fc_mac_legacy,
    })
}

fn parse_word6_or_95_fib(word_doc_stream: &[u8], base: FibBase) -> Result<WordFib, FibError> {
    let ccp_text = if word_doc_stream.len() >= 80 {
        r_u32(word_doc_stream, 76)?
    } else if word_doc_stream.len() >= 56 {
        r_u32(word_doc_stream, 52)?
    } else {
        base.fc_mac_legacy.saturating_sub(base.fc_min_legacy)
    };
    let ccp_ftn = if word_doc_stream.len() >= 84 {
        r_u32(word_doc_stream, 80)?
    } else {
        0
    };
    let ccp_hdd = if word_doc_stream.len() >= 88 {
        r_u32(word_doc_stream, 84)?
    } else {
        0
    };
    let ccp_mcr = if word_doc_stream.len() >= 92 {
        r_u32(word_doc_stream, 88)?
    } else {
        0
    };
    let ccp_atn = if word_doc_stream.len() >= 96 {
        r_u32(word_doc_stream, 92)?
    } else {
        0
    };
    let ccp_edn = if word_doc_stream.len() >= 100 {
        r_u32(word_doc_stream, 96)?
    } else {
        0
    };

    let mut fc_lcb = FibRgFcLcb97::default();
    if word_doc_stream.len() >= 0x170 {
        fc_lcb.stshf = read_pair_at_offset(word_doc_stream, 0x0060);
        fc_lcb.plcffnd_ref = read_pair_at_offset(word_doc_stream, 0x0068);
        fc_lcb.plcffnd_txt = read_pair_at_offset(word_doc_stream, 0x0070);
        fc_lcb.plcfand_ref = read_pair_at_offset(word_doc_stream, 0x0078);
        fc_lcb.plcfand_txt = read_pair_at_offset(word_doc_stream, 0x0080);
        fc_lcb.plcfsed = read_pair_at_offset(word_doc_stream, 0x0088);
        fc_lcb.plcfhdd = read_pair_at_offset(word_doc_stream, 0x00B0);
        fc_lcb.plcfbte_chpx = read_pair_at_offset(word_doc_stream, 0x00B8);
        fc_lcb.plcfbte_papx = read_pair_at_offset(word_doc_stream, 0x00C0);
        fc_lcb.sttbf_ffn = read_pair_at_offset(word_doc_stream, 0x00D0);
        fc_lcb.sttbf_bkmk = read_pair_at_offset(word_doc_stream, 0x0100);
        fc_lcb.plcfbkf = read_pair_at_offset(word_doc_stream, 0x0108);
        fc_lcb.plcfbkl = read_pair_at_offset(word_doc_stream, 0x0110);
        fc_lcb.dop = read_pair_at_offset(word_doc_stream, 0x0150);
        fc_lcb.sttbf_assoc = read_pair_at_offset(word_doc_stream, 0x0158);
        fc_lcb.clx = read_pair_at_offset(word_doc_stream, 0x0160);
    }

    let lid_fe = base.lid;
    let n_fib_new = base.n_fib;
    Ok(WordFib {
        base,
        lid_fe,
        cp_counts: SubdocCpCounts {
            cb_mac: word_doc_stream.len() as u32,
            ccp_text,
            ccp_ftn,
            ccp_hdd,
            ccp_mcr,
            ccp_atn,
            ccp_edn,
            ccp_txbx: 0,
            ccp_hdr_txbx: 0,
        },
        fc_lcb,
        n_fib_new,
    })
}

fn parse_rg_fc_lcb_97(word_doc: &[u8], fclcb_off: usize, cb_rg_fc_lcb: usize) -> FibRgFcLcb97 {
    let pair = |idx: usize| -> FcLcb {
        if idx < cb_rg_fc_lcb {
            read_pair_at_offset(word_doc, fclcb_off + idx * 8)
        } else {
            FcLcb::default()
        }
    };
    let mut fc_lcb = FibRgFcLcb97 {
        stshf_orig: pair(0),
        stshf: pair(1),
        plcffnd_ref: pair(2),
        plcffnd_txt: pair(3),
        plcfand_ref: pair(4),
        plcfand_txt: pair(5),
        plcfsed: pair(6),
        plcpad: pair(7),
        plcfphe: pair(8),
        sttbf_glsy: pair(9),
        plcf_glsy: pair(10),
        plcfhdd: pair(11),
        plcfbte_chpx: pair(12),
        plcfbte_papx: pair(13),
        plcfsea: pair(14),
        sttbf_ffn: pair(15),
        plcffld_mom: pair(16),
        plcffld_hdr: pair(17),
        plcffld_ftn: pair(18),
        plcffld_atn: pair(19),
        plcffld_mcr: pair(20),
        sttbf_bkmk: pair(21),
        plcfbkf: pair(22),
        plcfbkl: pair(23),
        cmds: pair(24),
        plcmcr: pair(25),
        sttbf_mcr: pair(26),
        pr_drvr: pair(27),
        pr_env_port: pair(28),
        pr_env_land: pair(29),
        wss: pair(30),
        dop: pair(31),
        sttbf_assoc: pair(32),
        clx: pair(33),
        plcfpgd_ftn: pair(34),
        autosave_source: pair(35),
        grp_xst_atn_owners: pair(36),
        sttbf_atn_bkmk: pair(37),
        plcdoa_mom: pair(38),
        plcdoa_hdr: pair(39),
        plcfspa_mom: pair(40),
        plcfspa_hdr: pair(41),
        plcfatn_bkf: pair(42),
        plcfatn_bkl: pair(43),
        pms: pair(44),
        form_fld_sttbs: pair(45),
        plcfend_ref: pair(46),
        plcfend_txt: pair(47),
        plcffld_edn: pair(48),
        plcfpgd_edn: pair(49),
        dgg_info: pair(50),
        sttbf_rmark: pair(51),
        sttbf_caption: pair(52),
        sttbf_auto_caption: pair(53),
        plcfwkb: pair(54),
        plcfspl: pair(55),
        plcftxbx_txt: pair(56),
        plcffld_txbx: pair(57),
        plcfhdr_txbx_txt: pair(58),
        plcffld_hdr_txbx: pair(59),
        stw_user: pair(60),
        sttb_ttmbd: pair(61),
        cookie_data: pair(62),
        pgd_mother_old: pair(63),
        bkd_mother_old: pair(64),
        pgd_ftn_old: pair(65),
        bkd_ftn_old: pair(66),
        pgd_edn_old: pair(67),
        bkd_edn_old: pair(68),
        sttbf_intl_fld: pair(69),
        route_slip: pair(70),
        sttb_saved_by: pair(71),
        sttb_fnm: pair(72),
        plf_lst: pair(73),
        plf_lfo: pair(74),
        plcftxbx_bkd: pair(75),
        plcftxbx_hdr_bkd: pair(76),
        doc_undo_word9: pair(77),
        rgb_use: pair(78),
        usp: pair(79),
        uskf: pair(80),
        plcupc_rgb_use: pair(81),
        plcupc_usp: pair(82),
        sttb_glsy_style: pair(83),
        plgosl: pair(84),
        plcocx: pair(85),
        plcfbte_lvc: pair(86),
        dw_low_date_time: pair(87),
        dw_high_date_time: pair(87),
        plcf_lvc_pre10: pair(88),
        plcf_asumy: pair(89),
        plcf_gram: pair(90),
        sttb_list_names: pair(91),
        sttbf_ussr: pair(92),
    };
    fc_lcb.dw_high_date_time = FcLcb {
        fc: fc_lcb.dw_low_date_time.lcb,
        lcb: 0,
    };
    fc_lcb
}

impl WordFib {
    /// Returns true if the FIB identifies a [MS-DOC] legacy 6.0 or 95 legacy document.
    pub fn is_word6_or_95(&self) -> bool {
        matches!(self.base.w_ident, 0xA5DC | 0xA697 | 0xA699) || self.base.n_fib < 0x00C1
    }

    /// Returns the active table stream name (`"1Table"` or `"0Table"`).
    pub(crate) fn table_stream_name(&self) -> &'static str {
        if self.base.use_1table {
            "1Table"
        } else {
            "0Table"
        }
    }

    /// Returns the effective [MS-DOC] version tag (`nFibNew` if present, otherwise `nFib`).
    pub fn effective_version(&self) -> u16 {
        if self.n_fib_new >= 0x00C1 {
            self.n_fib_new
        } else {
            self.base.n_fib
        }
    }

    /// Parses a [MS-DOC] legacy 6.0/95 or [MS-DOC] 97-2003 File Information Block from the `WordDocument` stream.
    pub fn parse(word_doc_stream: &[u8]) -> Result<Self, FibError> {
        let base = parse_fib_base(word_doc_stream)?;
        if matches!(base.w_ident, 0xA5DC | 0xA697 | 0xA699) || base.n_fib < 0x00C1 {
            return parse_word6_or_95_fib(word_doc_stream, base);
        }

        let csw = r_u16(word_doc_stream, 32)? as usize;
        let rgw_off = 34usize;
        let lid_fe = if csw >= 14 && rgw_off + 28 <= word_doc_stream.len() {
            r_u16(word_doc_stream, rgw_off + 26)?
        } else {
            base.lid
        };
        let cslw_pos = rgw_off.saturating_add(csw.saturating_mul(2));
        let cslw = r_u16(word_doc_stream, cslw_pos)? as usize;
        let rglw_off = cslw_pos + 2;
        let read_lw = |idx: usize| -> u32 {
            let p = rglw_off.saturating_add(idx.saturating_mul(4));
            if idx < cslw && p + 4 <= word_doc_stream.len() {
                u32::from_le_bytes([
                    word_doc_stream[p],
                    word_doc_stream[p + 1],
                    word_doc_stream[p + 2],
                    word_doc_stream[p + 3],
                ])
            } else {
                0
            }
        };

        let cp_counts = SubdocCpCounts {
            cb_mac: read_lw(0),
            ccp_text: read_lw(3),
            ccp_ftn: read_lw(4),
            ccp_hdd: read_lw(5),
            ccp_mcr: read_lw(6),
            ccp_atn: read_lw(7),
            ccp_edn: read_lw(8),
            ccp_txbx: read_lw(9),
            ccp_hdr_txbx: read_lw(10),
        };

        let cb_rg_fc_lcb_pos = rglw_off.saturating_add(cslw.saturating_mul(4));
        let cb_rg_fc_lcb = if cb_rg_fc_lcb_pos + 2 <= word_doc_stream.len() {
            r_u16(word_doc_stream, cb_rg_fc_lcb_pos)? as usize
        } else {
            0
        };
        let fclcb_off = cb_rg_fc_lcb_pos + 2;
        let fc_lcb = parse_rg_fc_lcb_97(word_doc_stream, fclcb_off, cb_rg_fc_lcb);

        let csw_new_pos = fclcb_off.saturating_add(cb_rg_fc_lcb.saturating_mul(8));
        let n_fib_new = if csw_new_pos + 4 <= word_doc_stream.len() {
            let csw_new = r_u16(word_doc_stream, csw_new_pos)?;
            if csw_new > 0 {
                r_u16(word_doc_stream, csw_new_pos + 2)?
            } else {
                base.n_fib
            }
        } else {
            base.n_fib
        };

        Ok(Self {
            base,
            lid_fe,
            cp_counts,
            fc_lcb,
            n_fib_new,
        })
    }
}
