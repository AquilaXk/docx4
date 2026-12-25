// SPDX-License-Identifier: MIT OR Apache-2.0
//! ECMA-376 §17.4.56 `w:tblLook` bitmask parser and §17.7.6 table conditional region solver.

use docx4_xml::XmlElement;

use crate::TableConditionRegion;

/// 16-bit bitmask corresponding to ECMA-376 §17.4.56 `w:tblLook` (`ST_ShortHexNumber`).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TblLookMask(pub u16);

impl TblLookMask {
    pub const FIRST_ROW: u16 = 0x0020;
    pub const LAST_ROW: u16 = 0x0040;
    pub const FIRST_COLUMN: u16 = 0x0080;
    pub const LAST_COLUMN: u16 = 0x0100;
    pub const NO_HBAND: u16 = 0x0200;
    pub const NO_VBAND: u16 = 0x0400;

    /// Standard ECMA-376 table default: first row enabled, horizontal banding enabled, vertical banding off.
    pub const WORD_DEFAULT: Self = Self(Self::FIRST_ROW | Self::FIRST_COLUMN | Self::NO_VBAND);

    /// Creates a mask from raw 16-bit `w:tblLook` flags.
    #[inline]
    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    /// Returns the raw 16-bit flag word.
    #[inline]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// Returns `true` when first-row conditional formatting is enabled.
    #[inline]
    pub const fn first_row(self) -> bool {
        (self.0 & Self::FIRST_ROW) != 0
    }

    /// Returns `true` when last-row conditional formatting is enabled.
    #[inline]
    pub const fn last_row(self) -> bool {
        (self.0 & Self::LAST_ROW) != 0
    }

    /// Returns `true` when first-column conditional formatting is enabled.
    #[inline]
    pub const fn first_column(self) -> bool {
        (self.0 & Self::FIRST_COLUMN) != 0
    }

    /// Returns `true` when last-column conditional formatting is enabled.
    #[inline]
    pub const fn last_column(self) -> bool {
        (self.0 & Self::LAST_COLUMN) != 0
    }

    /// Returns `true` when horizontal banding is enabled (`noHBand == 0`).
    #[inline]
    pub const fn h_banding_enabled(self) -> bool {
        (self.0 & Self::NO_HBAND) == 0
    }

    /// Returns `true` when vertical banding is enabled (`noVBand == 0`).
    #[inline]
    pub const fn v_banding_enabled(self) -> bool {
        (self.0 & Self::NO_VBAND) == 0
    }

    /// Formats the canonical 4-digit uppercase hex value for `w:tblLook/@w:val`.
    pub(crate) fn to_hex_val(self) -> String {
        format!("{:04X}", self.0)
    }

    /// Parses a `w:tblLook` XML element supporting both `w:val` hex and OOXML 2010+ boolean attributes.
    pub fn parse_xml_element(el: &XmlElement) -> Self {
        let mut bits = el
            .attr("w:val")
            .or_else(|| el.attr("val"))
            .and_then(|s| u16::from_str_radix(s.trim(), 16).ok())
            .unwrap_or(0);

        bits = apply_xml_bool_flag(el, "w:firstRow", "firstRow", bits, Self::FIRST_ROW);
        bits = apply_xml_bool_flag(el, "w:lastRow", "lastRow", bits, Self::LAST_ROW);
        bits = apply_xml_bool_flag(el, "w:firstColumn", "firstColumn", bits, Self::FIRST_COLUMN);
        bits = apply_xml_bool_flag(el, "w:lastColumn", "lastColumn", bits, Self::LAST_COLUMN);
        bits = apply_xml_bool_flag(el, "w:noHBand", "noHBand", bits, Self::NO_HBAND);
        bits = apply_xml_bool_flag(el, "w:noVBand", "noVBand", bits, Self::NO_VBAND);
        Self(bits)
    }

    /// Writes `w:val` and individual boolean attributes onto a `w:tblLook` XML element.
    pub fn to_xml_element(self) -> XmlElement {
        let mut el = XmlElement::new("w:tblLook");
        el.set_attr("w:val", self.to_hex_val());
        el.set_attr("w:firstRow", if self.first_row() { "1" } else { "0" });
        el.set_attr("w:lastRow", if self.last_row() { "1" } else { "0" });
        el.set_attr("w:firstColumn", if self.first_column() { "1" } else { "0" });
        el.set_attr("w:lastColumn", if self.last_column() { "1" } else { "0" });
        el.set_attr(
            "w:noHBand",
            if self.h_banding_enabled() { "0" } else { "1" },
        );
        el.set_attr(
            "w:noVBand",
            if self.v_banding_enabled() { "0" } else { "1" },
        );
        el
    }
}

fn apply_xml_bool_flag(el: &XmlElement, prefixed: &str, local: &str, bits: u16, flag: u16) -> u16 {
    let Some(raw) = el.attr(prefixed).or_else(|| el.attr(local)) else {
        return bits;
    };
    let on = !matches!(raw.trim(), "0" | "false" | "off");
    if on {
        bits | flag
    } else {
        bits & !flag
    }
}

/// Coordinates and banding dimensions of a single cell inside an ECMA-376 table grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TableGridPosition {
    pub row: usize,
    pub col: usize,
    pub row_count: usize,
    pub col_count: usize,
    pub row_band_size: usize,
    pub col_band_size: usize,
}

impl TableGridPosition {
    /// Creates a cell position with standard single-row and single-column band sizes.
    #[inline]
    pub const fn new(row: usize, col: usize, row_count: usize, col_count: usize) -> Self {
        Self {
            row,
            col,
            row_count,
            col_count,
            row_band_size: 1,
            col_band_size: 1,
        }
    }

    /// Sets custom horizontal and vertical band sizes (`w:tblStyleRowBandSize` / `w:tblStyleColBandSize`).
    #[inline]
    pub const fn with_band_sizes(mut self, row_band_size: usize, col_band_size: usize) -> Self {
        self.row_band_size = if row_band_size == 0 { 1 } else { row_band_size };
        self.col_band_size = if col_band_size == 0 { 1 } else { col_band_size };
        self
    }

    /// Returns `true` when the cell sits on the first row.
    #[inline]
    pub const fn is_first_row(self) -> bool {
        self.row == 0 && self.row_count > 0
    }

    /// Returns `true` when the cell sits on the last row.
    #[inline]
    pub const fn is_last_row(self) -> bool {
        self.row_count > 0 && self.row + 1 == self.row_count
    }

    /// Returns `true` when the cell sits on the first column.
    #[inline]
    pub const fn is_first_col(self) -> bool {
        self.col == 0 && self.col_count > 0
    }

    /// Returns `true` when the cell sits on the last column.
    #[inline]
    pub const fn is_last_col(self) -> bool {
        self.col_count > 0 && self.col + 1 == self.col_count
    }
}

/// 13-bit mask of active `TableConditionRegion` layers ordered by ECMA-376 §17.7.6 precedence.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TableRegionMask(pub u16);

impl TableRegionMask {
    pub const WHOLE_TABLE: u16 = 1 << 0;
    pub const BAND1_HORZ: u16 = 1 << 1;
    pub const BAND2_HORZ: u16 = 1 << 2;
    pub const BAND1_VERT: u16 = 1 << 3;
    pub const BAND2_VERT: u16 = 1 << 4;
    pub const FIRST_COL: u16 = 1 << 5;
    pub const LAST_COL: u16 = 1 << 6;
    pub const FIRST_ROW: u16 = 1 << 7;
    pub const LAST_ROW: u16 = 1 << 8;
    pub const NW_CELL: u16 = 1 << 9;
    pub const NE_CELL: u16 = 1 << 10;
    pub const SW_CELL: u16 = 1 << 11;
    pub const SE_CELL: u16 = 1 << 12;

    /// Canonical low-to-high precedence order of all 13 table conditional regions.
    pub const PRECEDENCE_ORDER: [TableConditionRegion; 13] = [
        TableConditionRegion::WholeTable,
        TableConditionRegion::Band1Horz,
        TableConditionRegion::Band2Horz,
        TableConditionRegion::Band1Vert,
        TableConditionRegion::Band2Vert,
        TableConditionRegion::FirstCol,
        TableConditionRegion::LastCol,
        TableConditionRegion::FirstRow,
        TableConditionRegion::LastRow,
        TableConditionRegion::NwCell,
        TableConditionRegion::NeCell,
        TableConditionRegion::SwCell,
        TableConditionRegion::SeCell,
    ];

    /// Creates an empty region mask.
    #[inline]
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Returns the raw 16-bit mask.
    #[inline]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// Converts a single `TableConditionRegion` to its bit constant.
    #[inline]
    pub const fn bit_for(region: TableConditionRegion) -> u16 {
        match region {
            TableConditionRegion::WholeTable => Self::WHOLE_TABLE,
            TableConditionRegion::Band1Horz => Self::BAND1_HORZ,
            TableConditionRegion::Band2Horz => Self::BAND2_HORZ,
            TableConditionRegion::Band1Vert => Self::BAND1_VERT,
            TableConditionRegion::Band2Vert => Self::BAND2_VERT,
            TableConditionRegion::FirstCol => Self::FIRST_COL,
            TableConditionRegion::LastCol => Self::LAST_COL,
            TableConditionRegion::FirstRow => Self::FIRST_ROW,
            TableConditionRegion::LastRow => Self::LAST_ROW,
            TableConditionRegion::NwCell => Self::NW_CELL,
            TableConditionRegion::NeCell => Self::NE_CELL,
            TableConditionRegion::SwCell => Self::SW_CELL,
            TableConditionRegion::SeCell => Self::SE_CELL,
        }
    }

    /// Builds a `TableRegionMask` from a slice of active regions.
    pub fn from_regions(regions: &[TableConditionRegion]) -> Self {
        let mut bits = 0u16;
        for &r in regions {
            bits |= Self::bit_for(r);
        }
        Self(bits)
    }

    /// Returns `true` when `region` is active in this mask.
    #[inline]
    pub const fn contains(self, region: TableConditionRegion) -> bool {
        (self.0 & Self::bit_for(region)) != 0
    }

    /// Inserts `region` into this mask.
    #[inline]
    pub fn insert(&mut self, region: TableConditionRegion) {
        self.0 |= Self::bit_for(region);
    }

    /// Returns the count of active conditional regions.
    #[inline]
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }

    /// Returns active regions ordered from lowest precedence (`WholeTable`) to highest (`SeCell`).
    pub fn to_ordered_vec(self) -> Vec<TableConditionRegion> {
        let mut out = Vec::with_capacity(self.count() as usize);
        for &region in &Self::PRECEDENCE_ORDER {
            if self.contains(region) {
                out.push(region);
            }
        }
        out
    }

    /// Returns active regions ordered from highest precedence (`SeCell`) down to `WholeTable`.
    pub(crate) fn to_reverse_ordered_vec(self) -> Vec<TableConditionRegion> {
        let mut out = self.to_ordered_vec();
        out.reverse();
        out
    }

    /// Returns the single highest-precedence active region for quick border/shading tie-breaking.
    pub fn highest_precedence(self) -> Option<TableConditionRegion> {
        Self::PRECEDENCE_ORDER
            .iter()
            .rev()
            .find(|&&region| self.contains(region))
            .copied()
    }
}

/// Solves all active `TableConditionRegion` flags for a cell given `w:tblLook` and grid position.
pub fn solve_table_cell_regions(look: TblLookMask, pos: TableGridPosition) -> TableRegionMask {
    let mut mask = TableRegionMask(TableRegionMask::WHOLE_TABLE);
    if pos.row_count == 0
        || pos.col_count == 0
        || pos.row >= pos.row_count
        || pos.col >= pos.col_count
    {
        return mask;
    }

    let in_first_row = look.first_row() && pos.is_first_row();
    let in_last_row = look.last_row() && pos.is_last_row() && (!in_first_row || pos.row_count > 1);
    let in_first_col = look.first_column() && pos.is_first_col();
    let in_last_col =
        look.last_column() && pos.is_last_col() && (!in_first_col || pos.col_count > 1);

    apply_banding_regions(
        &mut mask,
        look,
        pos,
        in_first_row,
        in_last_row,
        in_first_col,
        in_last_col,
    );
    apply_edge_and_corner_regions(
        &mut mask,
        in_first_row,
        in_last_row,
        in_first_col,
        in_last_col,
    );
    mask
}

fn apply_banding_regions(
    mask: &mut TableRegionMask,
    look: TblLookMask,
    pos: TableGridPosition,
    in_first_row: bool,
    in_last_row: bool,
    in_first_col: bool,
    in_last_col: bool,
) {
    if look.h_banding_enabled() && !in_first_row && !in_last_row {
        let row_offset = if look.first_row() {
            pos.row.saturating_sub(1)
        } else {
            pos.row
        };
        let band = (row_offset / pos.row_band_size.max(1)) % 2;
        if band == 0 {
            mask.insert(TableConditionRegion::Band1Horz);
        } else {
            mask.insert(TableConditionRegion::Band2Horz);
        }
    }

    if look.v_banding_enabled() && !in_first_col && !in_last_col {
        let col_offset = if look.first_column() {
            pos.col.saturating_sub(1)
        } else {
            pos.col
        };
        let band = (col_offset / pos.col_band_size.max(1)) % 2;
        if band == 0 {
            mask.insert(TableConditionRegion::Band1Vert);
        } else {
            mask.insert(TableConditionRegion::Band2Vert);
        }
    }
}

fn apply_edge_and_corner_regions(
    mask: &mut TableRegionMask,
    in_first_row: bool,
    in_last_row: bool,
    in_first_col: bool,
    in_last_col: bool,
) {
    if in_first_col {
        mask.insert(TableConditionRegion::FirstCol);
    }
    if in_last_col {
        mask.insert(TableConditionRegion::LastCol);
    }
    if in_first_row {
        mask.insert(TableConditionRegion::FirstRow);
    }
    if in_last_row {
        mask.insert(TableConditionRegion::LastRow);
    }
    if in_first_row && in_first_col {
        mask.insert(TableConditionRegion::NwCell);
    }
    if in_first_row && in_last_col {
        mask.insert(TableConditionRegion::NeCell);
    }
    if in_last_row && in_first_col {
        mask.insert(TableConditionRegion::SwCell);
    }
    if in_last_row && in_last_col {
        mask.insert(TableConditionRegion::SeCell);
    }
}

/// Returns the precedence weight (`0..=12`) of a conditional region per ECMA-376 §17.7.6.
#[inline]
pub const fn table_region_precedence(region: TableConditionRegion) -> u8 {
    match region {
        TableConditionRegion::WholeTable => 0,
        TableConditionRegion::Band1Horz => 1,
        TableConditionRegion::Band2Horz => 2,
        TableConditionRegion::Band1Vert => 3,
        TableConditionRegion::Band2Vert => 4,
        TableConditionRegion::FirstCol => 5,
        TableConditionRegion::LastCol => 6,
        TableConditionRegion::FirstRow => 7,
        TableConditionRegion::LastRow => 8,
        TableConditionRegion::NwCell => 9,
        TableConditionRegion::NeCell => 10,
        TableConditionRegion::SwCell => 11,
        TableConditionRegion::SeCell => 12,
    }
}
