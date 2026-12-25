// SPDX-License-Identifier: MIT OR Apache-2.0
//! Structured binary builders for `[MS-EMF]`, `[MS-WMF]` (Aldus Placeable & Standard),
//! Apple QuickDraw `PICT` v2, and Fail-Closed pre-flight metafile binary structural validator.

use crate::gdi_state::XForm2D;
use crate::{
    sniff_metafile_format, ColorRgba, MetafileError, MetafileFormat, MetafileLimits, PointF, RectF,
};

/// Structural validation summary produced by `validate_metafile_binary_strict`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetafileValidationReport {
    pub format: MetafileFormat,
    pub total_bytes: usize,
    pub record_count: usize,
    pub has_eof_record: bool,
    pub aldus_checksum_valid: Option<bool>,
}

/// Strictly validates an EMF, WMF, or PICT binary stream against `MetafileLimits` Fail-Closed.
pub fn validate_metafile_binary_strict(
    bytes: &[u8],
    limits: &MetafileLimits,
) -> Result<MetafileValidationReport, MetafileError> {
    let format = sniff_metafile_format(bytes).ok_or(MetafileError::UnrecognizedFormat)?;
    match format {
        MetafileFormat::Emf | MetafileFormat::EmfPlusDual => {
            validate_emf_binary(bytes, format, limits)
        }
        MetafileFormat::AldusPlaceableWmf | MetafileFormat::StandardWmf => {
            validate_wmf_binary(bytes, format, limits)
        }
        MetafileFormat::MacPictV1 | MetafileFormat::MacPictV2 => {
            validate_pict_binary(bytes, format, limits)
        }
    }
}

fn validate_emf_binary(
    bytes: &[u8],
    format: MetafileFormat,
    limits: &MetafileLimits,
) -> Result<MetafileValidationReport, MetafileError> {
    if bytes.len() < 88 {
        return Err(MetafileError::TruncatedRecord);
    }
    let declared_bytes = read_le_u32(bytes, 48) as usize;
    if declared_bytes < 88 || declared_bytes > bytes.len() {
        return Err(MetafileError::MalformedHeader("EMF nBytes exceeds buffer"));
    }
    let mut pos = 0usize;
    let mut count = 0usize;
    let mut has_eof = false;
    while pos + 8 <= declared_bytes {
        let rtype = read_le_u32(bytes, pos);
        let rsize = read_le_u32(bytes, pos + 4) as usize;
        if rsize < 8 || !rsize.is_multiple_of(4) || pos + rsize > declared_bytes {
            return Err(MetafileError::TruncatedRecord);
        }
        count += 1;
        if count > limits.max_records {
            return Err(MetafileError::RecordLimitExceeded {
                count,
                max: limits.max_records,
            });
        }
        pos += rsize;
        if rtype == 14 {
            has_eof = true;
            break;
        }
    }
    Ok(MetafileValidationReport {
        format,
        total_bytes: declared_bytes,
        record_count: count,
        has_eof_record: has_eof,
        aldus_checksum_valid: None,
    })
}

fn validate_wmf_binary(
    bytes: &[u8],
    format: MetafileFormat,
    limits: &MetafileLimits,
) -> Result<MetafileValidationReport, MetafileError> {
    let (start, aldus_ok) = validate_wmf_header_prefix(bytes, format)?;
    let (pos, count, has_eof) = scan_wmf_records(bytes, start + 18, limits)?;
    Ok(MetafileValidationReport {
        format,
        total_bytes: pos,
        record_count: count,
        has_eof_record: has_eof,
        aldus_checksum_valid: aldus_ok,
    })
}

fn validate_wmf_header_prefix(
    bytes: &[u8],
    format: MetafileFormat,
) -> Result<(usize, Option<bool>), MetafileError> {
    let (start, aldus_ok) = if format == MetafileFormat::AldusPlaceableWmf {
        if bytes.len() < 40 {
            return Err(MetafileError::TruncatedRecord);
        }
        let mut xor_sum = 0u16;
        for i in 0..10 {
            xor_sum ^= read_le_u16(bytes, i * 2);
        }
        (22usize, Some(xor_sum == read_le_u16(bytes, 20)))
    } else {
        (0usize, None)
    };
    if start + 18 > bytes.len() {
        return Err(MetafileError::TruncatedRecord);
    }
    Ok((start, aldus_ok))
}

fn scan_wmf_records(
    bytes: &[u8],
    mut pos: usize,
    limits: &MetafileLimits,
) -> Result<(usize, usize, bool), MetafileError> {
    let mut count = 0usize;
    let mut has_eof = false;
    while pos + 6 <= bytes.len() {
        let size_words = read_le_u32(bytes, pos) as usize;
        let func = read_le_u16(bytes, pos + 4);
        let rbytes = size_words.saturating_mul(2);
        if rbytes < 6 || pos + rbytes > bytes.len() {
            return Err(MetafileError::TruncatedRecord);
        }
        count += 1;
        if count > limits.max_records {
            return Err(MetafileError::RecordLimitExceeded {
                count,
                max: limits.max_records,
            });
        }
        pos += rbytes;
        if func == 0x0000 {
            has_eof = true;
            break;
        }
    }
    Ok((pos, count, has_eof))
}

fn validate_pict_binary(
    bytes: &[u8],
    format: MetafileFormat,
    limits: &MetafileLimits,
) -> Result<MetafileValidationReport, MetafileError> {
    let base = if bytes.len() >= 526 && bytes[522] == 0x00 && bytes[523] == 0x11 {
        512usize
    } else {
        0usize
    };
    if bytes.len() < base + 14 {
        return Err(MetafileError::TruncatedRecord);
    }
    if limits.max_records == 0 {
        return Err(MetafileError::RecordLimitExceeded { count: 1, max: 0 });
    }
    let has_eof = bytes.len() >= 2 && bytes[bytes.len() - 2..] == [0x00, 0xFF];
    Ok(MetafileValidationReport {
        format,
        total_bytes: bytes.len(),
        record_count: 1,
        has_eof_record: has_eof,
        aldus_checksum_valid: None,
    })
}

/// Structured builder for `[MS-EMF]` binary streams with world transforms, GDI objects, and EMF+ comments.
pub struct EmfStreamBuilder {
    bounds: RectF,
    body: Vec<u8>,
    record_count: u32,
    max_handle: u16,
}

impl EmfStreamBuilder {
    /// Starts a new EMF stream with logical bounds in twips.
    pub fn new(bounds: RectF) -> Self {
        let n = bounds.normalized();
        let mut b = Self {
            bounds: n,
            body: Vec::new(),
            record_count: 1,
            max_handle: 1,
        };
        let mut ext = Vec::with_capacity(8);
        ext.extend_from_slice(&(n.width().round().max(1.0) as i32).to_le_bytes());
        ext.extend_from_slice(&(n.height().round().max(1.0) as i32).to_le_bytes());
        b.push_raw_record(9, &ext);
        b.push_raw_record(11, &ext);
        b
    }

    /// Appends a raw 4-byte-aligned EMF record `(record_type, payload)`.
    pub(crate) fn push_raw_record(&mut self, record_type: u32, payload: &[u8]) -> &mut Self {
        let pad = (4 - (payload.len() % 4)) % 4;
        let rsize = (8 + payload.len() + pad) as u32;
        self.body.extend_from_slice(&record_type.to_le_bytes());
        self.body.extend_from_slice(&rsize.to_le_bytes());
        self.body.extend_from_slice(payload);
        for _ in 0..pad {
            self.body.push(0);
        }
        self.record_count += 1;
        self
    }

    /// Emits `EMR_CREATEPEN` (38) and selects it into the DC via `EMR_SELECTOBJECT` (37).
    pub fn create_and_select_pen(
        &mut self,
        handle: u32,
        style: u32,
        width: i32,
        color: ColorRgba,
    ) -> &mut Self {
        self.max_handle = self.max_handle.max((handle as u16).saturating_add(1));
        let mut p = Vec::with_capacity(20);
        p.extend_from_slice(&handle.to_le_bytes());
        p.extend_from_slice(&style.to_le_bytes());
        p.extend_from_slice(&width.to_le_bytes());
        p.extend_from_slice(&0i32.to_le_bytes());
        p.extend_from_slice(&color.to_colorref().to_le_bytes());
        self.push_raw_record(38, &p);
        self.push_raw_record(37, &handle.to_le_bytes())
    }

    /// Emits `EMR_CREATEBRUSHINDIRECT` (39) and selects it via `EMR_SELECTOBJECT` (37).
    pub fn create_and_select_brush(
        &mut self,
        handle: u32,
        style: u32,
        color: ColorRgba,
        hatch: u32,
    ) -> &mut Self {
        self.max_handle = self.max_handle.max((handle as u16).saturating_add(1));
        let mut p = Vec::with_capacity(16);
        p.extend_from_slice(&handle.to_le_bytes());
        p.extend_from_slice(&style.to_le_bytes());
        p.extend_from_slice(&color.to_colorref().to_le_bytes());
        p.extend_from_slice(&hatch.to_le_bytes());
        self.push_raw_record(39, &p);
        self.push_raw_record(37, &handle.to_le_bytes())
    }

    /// Emits `EMR_SETWORLDTRANSFORM` (35).
    pub fn set_world_transform(&mut self, xf: XForm2D) -> &mut Self {
        let mut p = Vec::with_capacity(24);
        for v in [xf.m11, xf.m12, xf.m21, xf.m22, xf.dx, xf.dy] {
            p.extend_from_slice(&v.to_bits().to_le_bytes());
        }
        self.push_raw_record(35, &p)
    }

    /// Emits `EMR_SAVEDC` (33).
    pub fn save_dc(&mut self) -> &mut Self {
        self.push_raw_record(33, &[])
    }

    /// Emits `EMR_RESTOREDC` (34) with relative level `-1`.
    pub fn restore_dc(&mut self) -> &mut Self {
        self.push_raw_record(34, &(-1i32).to_le_bytes())
    }

    /// Emits `EMR_INTERSECTCLIPRECT` (30).
    pub fn intersect_clip_rect(&mut self, r: RectF) -> &mut Self {
        self.push_raw_record(30, &encode_rect_i32(r))
    }

    /// Emits `EMR_RECTANGLE` (43).
    pub fn rectangle(&mut self, r: RectF) -> &mut Self {
        self.push_raw_record(43, &encode_rect_i32(r))
    }

    /// Emits `EMR_ELLIPSE` (42).
    pub fn ellipse(&mut self, r: RectF) -> &mut Self {
        self.push_raw_record(42, &encode_rect_i32(r))
    }

    /// Emits `EMR_POLYGON` (3) with 32-bit integer coordinates.
    pub fn polygon(&mut self, pts: &[PointF]) -> &mut Self {
        let mut p = Vec::with_capacity(20 + pts.len() * 8);
        p.extend_from_slice(&[0u8; 16]);
        p.extend_from_slice(&(pts.len() as u32).to_le_bytes());
        for pt in pts {
            p.extend_from_slice(&(pt.x.round() as i32).to_le_bytes());
            p.extend_from_slice(&(pt.y.round() as i32).to_le_bytes());
        }
        self.push_raw_record(3, &p)
    }

    /// Emits an `EMR_COMMENT` (70) carrying an `EMF+` (`"EMF+"`) payload block.
    pub fn emfplus_comment(&mut self, emfplus_records: &[u8]) -> &mut Self {
        let data_size = (4 + emfplus_records.len()) as u32;
        let mut p = Vec::with_capacity(8 + emfplus_records.len());
        p.extend_from_slice(&data_size.to_le_bytes());
        p.extend_from_slice(b"EMF+");
        p.extend_from_slice(emfplus_records);
        self.push_raw_record(70, &p)
    }

    /// Finalizes the EMF stream with `EMR_EOF` (14) and returns the complete binary.
    pub fn finish(mut self) -> Vec<u8> {
        self.push_raw_record(14, &[0u8; 12]);
        let w = self.bounds.width().round().max(1.0) as i32;
        let h = self.bounds.height().round().max(1.0) as i32;
        let w_mm = ((w as f64) * 2540.0 / 1440.0).round() as i32;
        let h_mm = ((h as f64) * 2540.0 / 1440.0).round() as i32;
        let hdr_size = 88u32;
        let total_bytes = hdr_size + (self.body.len() as u32);
        let mut out = Vec::with_capacity(total_bytes as usize);
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&hdr_size.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&w_mm.to_le_bytes());
        out.extend_from_slice(&h_mm.to_le_bytes());
        out.extend_from_slice(b" EMF");
        out.extend_from_slice(&0x0001_0000u32.to_le_bytes());
        out.extend_from_slice(&total_bytes.to_le_bytes());
        out.extend_from_slice(&self.record_count.to_le_bytes());
        out.extend_from_slice(&self.max_handle.max(2).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&1440i32.to_le_bytes());
        out.extend_from_slice(&1440i32.to_le_bytes());
        out.extend_from_slice(&25i32.to_le_bytes());
        out.extend_from_slice(&25i32.to_le_bytes());
        out.extend_from_slice(&self.body);
        out
    }
}

/// Structured builder for `[MS-WMF]` binary streams (Aldus Placeable & Standard WMF).
pub struct WmfStreamBuilder {
    width: i16,
    height: i16,
    inch: u16,
    records: Vec<u8>,
    max_record_words: u32,
    object_count: u16,
}

impl WmfStreamBuilder {
    /// Initializes a WMF stream covering `(0, 0)..(width, height)` at `inch` logical units/inch.
    pub fn new(width: i16, height: i16, inch: u16) -> Self {
        let mut b = Self {
            width: width.max(1),
            height: height.max(1),
            inch: inch.max(72),
            records: Vec::new(),
            max_record_words: 3,
            object_count: 0,
        };
        b.push_record(0x020B, &[0, 0]);
        b.push_record(0x020C, &[b.height as u16, b.width as u16]);
        b
    }

    /// Appends a raw WMF record with 16-bit parameter words.
    pub(crate) fn push_record(&mut self, func: u16, params: &[u16]) -> &mut Self {
        let words = (3 + params.len()) as u32;
        self.max_record_words = self.max_record_words.max(words);
        self.records.extend_from_slice(&words.to_le_bytes());
        self.records.extend_from_slice(&func.to_le_bytes());
        for &w in params {
            self.records.extend_from_slice(&w.to_le_bytes());
        }
        self
    }

    /// Emits `META_CREATEPENINDIRECT` (0x02FA) and selects the newly created object slot.
    pub fn create_and_select_pen(&mut self, style: u16, width: i16, color: ColorRgba) -> &mut Self {
        let cr = color.to_colorref();
        let slot = self.object_count;
        self.object_count += 1;
        self.push_record(
            0x02FA,
            &[
                style,
                width as u16,
                0,
                (cr & 0xFFFF) as u16,
                ((cr >> 16) & 0xFFFF) as u16,
            ],
        );
        self.push_record(0x012D, &[slot])
    }

    /// Emits `META_CREATEBRUSHINDIRECT` (0x02FC) and selects the newly created object slot.
    pub fn create_and_select_brush(
        &mut self,
        style: u16,
        color: ColorRgba,
        hatch: u16,
    ) -> &mut Self {
        let cr = color.to_colorref();
        let slot = self.object_count;
        self.object_count += 1;
        self.push_record(
            0x02FC,
            &[
                style,
                (cr & 0xFFFF) as u16,
                ((cr >> 16) & 0xFFFF) as u16,
                hatch,
            ],
        );
        self.push_record(0x012D, &[slot])
    }

    /// Emits `META_RECTANGLE` (0x041B) with `(left, top, right, bottom)`.
    pub fn rectangle(&mut self, left: i16, top: i16, right: i16, bottom: i16) -> &mut Self {
        self.push_record(
            0x041B,
            &[bottom as u16, right as u16, top as u16, left as u16],
        )
    }

    /// Emits `META_ELLIPSE` (0x0418) with `(left, top, right, bottom)`.
    pub fn ellipse(&mut self, left: i16, top: i16, right: i16, bottom: i16) -> &mut Self {
        self.push_record(
            0x0418,
            &[bottom as u16, right as u16, top as u16, left as u16],
        )
    }

    /// Emits `META_POLYGON` (0x0324).
    pub fn polygon(&mut self, pts: &[(i16, i16)]) -> &mut Self {
        let mut params = Vec::with_capacity(1 + pts.len() * 2);
        params.push(pts.len() as u16);
        for &(x, y) in pts {
            params.push(x as u16);
            params.push(y as u16);
        }
        self.push_record(0x0324, &params)
    }

    /// Finalizes as a Standard WMF or Aldus Placeable WMF (`placeable = true`).
    pub fn finish(mut self, placeable: bool) -> Vec<u8> {
        self.push_record(0x0000, &[]);
        let file_words = (9 + self.records.len() / 2) as u32;
        let mut out =
            Vec::with_capacity((if placeable { 22 } else { 0 }) + 18 + self.records.len());
        if placeable {
            write_aldus_header(&mut out, self.width, self.height, self.inch);
        }
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&9u16.to_le_bytes());
        out.extend_from_slice(&0x0300u16.to_le_bytes());
        out.extend_from_slice(&file_words.to_le_bytes());
        out.extend_from_slice(&self.object_count.max(1).to_le_bytes());
        out.extend_from_slice(&self.max_record_words.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&self.records);
        out
    }
}

fn write_aldus_header(out: &mut Vec<u8>, width: i16, height: i16, inch: u16) {
    let start = out.len();
    out.extend_from_slice(&0x9AC6_CDD7u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0i16.to_le_bytes());
    out.extend_from_slice(&0i16.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&inch.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    let mut xor_sum = 0u16;
    for i in 0..10 {
        xor_sum ^= read_le_u16(&out[start..], i * 2);
    }
    out.extend_from_slice(&xor_sum.to_le_bytes());
}

/// Structured builder for Apple QuickDraw `PICT` v2 binary streams.
pub struct PictV2Builder {
    width: i16,
    height: i16,
    ops: Vec<u8>,
}

impl PictV2Builder {
    /// Initializes a QuickDraw PICT v2 frame `(0, 0)..(width, height)` in points.
    pub fn new(width: i16, height: i16) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            ops: Vec::new(),
        }
    }

    /// Sets the foreground RGB color (`RGBFgCol` opcode `0x001A`).
    pub fn set_fg_color(&mut self, color: ColorRgba) -> &mut Self {
        self.ops.extend_from_slice(&0x001Au16.to_be_bytes());
        self.ops
            .extend_from_slice(&((color.r as u16) * 257).to_be_bytes());
        self.ops
            .extend_from_slice(&((color.g as u16) * 257).to_be_bytes());
        self.ops
            .extend_from_slice(&((color.b as u16) * 257).to_be_bytes());
        self
    }

    /// Emits `paintRect` (`0x0031`).
    pub fn paint_rect(&mut self, top: i16, left: i16, bottom: i16, right: i16) -> &mut Self {
        self.ops.extend_from_slice(&0x0031u16.to_be_bytes());
        self.ops.extend_from_slice(&top.to_be_bytes());
        self.ops.extend_from_slice(&left.to_be_bytes());
        self.ops.extend_from_slice(&bottom.to_be_bytes());
        self.ops.extend_from_slice(&right.to_be_bytes());
        self
    }

    /// Emits `frameOval` (`0x0050`).
    pub fn frame_oval(&mut self, top: i16, left: i16, bottom: i16, right: i16) -> &mut Self {
        self.ops.extend_from_slice(&0x0050u16.to_be_bytes());
        self.ops.extend_from_slice(&top.to_be_bytes());
        self.ops.extend_from_slice(&left.to_be_bytes());
        self.ops.extend_from_slice(&bottom.to_be_bytes());
        self.ops.extend_from_slice(&right.to_be_bytes());
        self
    }

    /// Finalizes the QuickDraw PICT v2 binary with version opcode `0x0011 0x02FF` and `0x00FF` EOF.
    pub fn finish(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(40 + self.ops.len());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&0i16.to_be_bytes());
        out.extend_from_slice(&0i16.to_be_bytes());
        out.extend_from_slice(&self.height.to_be_bytes());
        out.extend_from_slice(&self.width.to_be_bytes());
        out.extend_from_slice(&0x0011u16.to_be_bytes());
        out.extend_from_slice(&0x02FFu16.to_be_bytes());
        out.extend_from_slice(&0x0C00u16.to_be_bytes());
        out.extend_from_slice(&(-1i16).to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&0i32.to_be_bytes());
        out.extend_from_slice(&0i32.to_be_bytes());
        out.extend_from_slice(&((self.width as i32) << 16).to_be_bytes());
        out.extend_from_slice(&((self.height as i32) << 16).to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&self.ops);
        out.extend_from_slice(&0x00FFu16.to_be_bytes());
        out
    }
}

fn encode_rect_i32(r: RectF) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&(r.left.round() as i32).to_le_bytes());
    out[4..8].copy_from_slice(&(r.top.round() as i32).to_le_bytes());
    out[8..12].copy_from_slice(&(r.right.round() as i32).to_le_bytes());
    out[12..16].copy_from_slice(&(r.bottom.round() as i32).to_le_bytes());
    out
}

#[inline]
fn read_le_u16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

#[inline]
fn read_le_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
