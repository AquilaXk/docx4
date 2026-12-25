// SPDX-License-Identifier: MIT OR Apache-2.0
//! `[MS-ODRAW]` Escher / OfficeArt record tree parser, `OfficeArtFOPT` property decoder,
//! MSOSPT preset geometry mapper, and DrawingML (`<w:drawing>`) emitter with Fail-Closed bounds.

/// Fail-Closed security bounds for `[MS-ODRAW]` OfficeArt container parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EscherLimits {
    pub max_depth: u8,
    pub max_records: usize,
    pub max_properties: usize,
    pub max_payload_bytes: usize,
}

impl Default for EscherLimits {
    fn default() -> Self {
        Self {
            max_depth: 16,
            max_records: 32_768,
            max_properties: 4_096,
            max_payload_bytes: 32 * 1024 * 1024,
        }
    }
}

/// Error returned when an Escher/OfficeArt stream violates structure or security bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EscherError {
    PayloadTooLarge {
        bytes: usize,
        limit: usize,
    },
    MaxDepthExceeded {
        depth: u8,
        limit: u8,
    },
    MaxRecordsExceeded {
        records: usize,
        limit: usize,
    },
    TruncatedRecordHeader {
        offset: usize,
    },
    RecordOutOfBounds {
        offset: usize,
        length: usize,
        available: usize,
    },
}

impl std::fmt::Display for EscherError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PayloadTooLarge { bytes, limit } => {
                write!(f, "Escher payload {} exceeds limit {}", bytes, limit)
            }
            Self::MaxDepthExceeded { depth, limit } => {
                write!(f, "Escher nesting depth {} exceeds limit {}", depth, limit)
            }
            Self::MaxRecordsExceeded { records, limit } => {
                write!(f, "Escher record count {} exceeds limit {}", records, limit)
            }
            Self::TruncatedRecordHeader { offset } => {
                write!(f, "truncated Escher record header at offset {}", offset)
            }
            Self::RecordOutOfBounds {
                offset,
                length,
                available,
            } => write!(
                f,
                "Escher record at {} length {} exceeds available {}",
                offset, length, available
            ),
        }
    }
}

impl std::error::Error for EscherError {}

/// Decoded 8-byte `[MS-ODRAW]` record header (`rh`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EscherRecordHeader {
    pub version: u8,
    pub instance: u16,
    pub record_type: u16,
    pub length: u32,
}

impl EscherRecordHeader {
    /// Returns true if `version == 0x0F`, indicating a container record with child records.
    pub(crate) fn is_container(self) -> bool {
        self.version == 0x0F
    }
}

/// Parsed `[MS-ODRAW]` tree node (either a container with children or an atomic payload).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EscherNode {
    pub header: EscherRecordHeader,
    pub children: Vec<EscherNode>,
    pub payload: Vec<u8>,
}

/// Single property from `OfficeArtFOPT` (`0xF00B`), `OfficeArtSecondaryFOPT` (`0xF121`), or `0xF122`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EscherOptProp {
    pub pid: u16,
    pub is_blip_id: bool,
    pub is_complex: bool,
    pub value: u32,
    pub complex_data: Vec<u8>,
}

/// Decoded `OfficeArtFSP` (`0xF00A`) shape flags and identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EscherShapeFlags {
    pub spid: u32,
    pub shape_type: u16,
    pub is_group: bool,
    pub is_child: bool,
    pub is_patriarch: bool,
    pub is_deleted: bool,
    pub is_ole_shape: bool,
    pub flip_h: bool,
    pub flip_v: bool,
    pub is_connector: bool,
    pub has_anchor: bool,
    pub is_background: bool,
    pub has_shape_type: bool,
}

/// Decoded rectangular bounding box (in twips or child-group units).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EscherRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl EscherRect {
    /// Computes width clamped to at least 1 unit.
    pub fn width(self) -> i32 {
        (self.right - self.left).max(1)
    }

    /// Computes height clamped to at least 1 unit.
    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(1)
    }

    /// Converts twip extents into OOXML EMUs (1 twip = 635 EMU) clamped to safe bounds.
    pub(crate) fn extents_emu(self) -> (i64, i64) {
        let cx = (self.width() as i64)
            .saturating_mul(635)
            .clamp(91_440, 12_192_000);
        let cy = (self.height() as i64)
            .saturating_mul(635)
            .clamp(91_440, 12_192_000);
        (cx, cy)
    }
}

/// Complete resolved OfficeArt shape extracted from an `OfficeArtSpContainer` (`0xF004`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResolvedEscherShape {
    pub flags: EscherShapeFlags,
    pub preset_geom: &'static str,
    pub rect: Option<EscherRect>,
    pub rotation_60k_deg: i32,
    pub fill_color_hex: Option<String>,
    pub fill_enabled: bool,
    pub line_color_hex: Option<String>,
    pub line_width_emu: i32,
    pub line_enabled: bool,
    pub blip_id: Option<u32>,
    pub shape_name: Option<String>,
    pub alt_text: Option<String>,
    pub hyperlink_hint: Option<String>,
    pub crop_top_16_16: i32,
    pub crop_bottom_16_16: i32,
    pub crop_left_16_16: i32,
    pub crop_right_16_16: i32,
    pub client_textbox_id: Option<u32>,
}

/// Decoded `OfficeArtFBSE` (`0xF007`) BLIP store entry metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EscherBlipStoreEntry {
    pub win32_type: u8,
    pub mac_type: u8,
    pub uid_md4: [u8; 16],
    pub tag: u16,
    pub size_bytes: u32,
    pub ref_count: u32,
    pub delay_offset: u32,
    pub usage: u8,
    pub name: Option<String>,
}

fn r_u16(b: &[u8], off: usize) -> Option<u16> {
    if off + 2 <= b.len() {
        Some(u16::from_le_bytes([b[off], b[off + 1]]))
    } else {
        None
    }
}

fn r_u32(b: &[u8], off: usize) -> Option<u32> {
    if off + 4 <= b.len() {
        Some(u32::from_le_bytes([
            b[off],
            b[off + 1],
            b[off + 2],
            b[off + 3],
        ]))
    } else {
        None
    }
}

fn r_i32(b: &[u8], off: usize) -> Option<i32> {
    r_u32(b, off).map(|v| v as i32)
}

/// Parses an 8-byte Escher record header at `offset`.
pub(crate) fn parse_escher_header(
    buf: &[u8],
    offset: usize,
) -> Result<EscherRecordHeader, EscherError> {
    if offset.saturating_add(8) > buf.len() {
        return Err(EscherError::TruncatedRecordHeader { offset });
    }
    let ver_inst = u16::from_le_bytes([buf[offset], buf[offset + 1]]);
    let record_type = u16::from_le_bytes([buf[offset + 2], buf[offset + 3]]);
    let length = u32::from_le_bytes([
        buf[offset + 4],
        buf[offset + 5],
        buf[offset + 6],
        buf[offset + 7],
    ]);
    Ok(EscherRecordHeader {
        version: (ver_inst & 0x000F) as u8,
        instance: ver_inst >> 4,
        record_type,
        length,
    })
}

/// Parses a complete `[MS-ODRAW]` record forest enforcing depth, count, and size limits.
pub fn parse_escher_tree(buf: &[u8], limits: EscherLimits) -> Result<Vec<EscherNode>, EscherError> {
    if buf.len() > limits.max_payload_bytes {
        return Err(EscherError::PayloadTooLarge {
            bytes: buf.len(),
            limit: limits.max_payload_bytes,
        });
    }
    let mut record_count = 0usize;
    parse_escher_children(buf, 0, limits, &mut record_count)
}

fn parse_escher_children(
    buf: &[u8],
    depth: u8,
    limits: EscherLimits,
    record_count: &mut usize,
) -> Result<Vec<EscherNode>, EscherError> {
    if depth > limits.max_depth {
        return Err(EscherError::MaxDepthExceeded {
            depth,
            limit: limits.max_depth,
        });
    }
    let mut nodes = Vec::new();
    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        *record_count += 1;
        if *record_count > limits.max_records {
            return Err(EscherError::MaxRecordsExceeded {
                records: *record_count,
                limit: limits.max_records,
            });
        }
        let header = parse_escher_header(buf, pos)?;
        let len = header.length as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(len);
        if body_end > buf.len() {
            return Err(EscherError::RecordOutOfBounds {
                offset: pos,
                length: len,
                available: buf.len().saturating_sub(body_start),
            });
        }
        let body = &buf[body_start..body_end];
        pos = body_end;
        let node = if header.is_container() && is_known_container_type(header.record_type) {
            let children = parse_escher_children(body, depth + 1, limits, record_count)?;
            EscherNode {
                header,
                children,
                payload: Vec::new(),
            }
        } else {
            EscherNode {
                header,
                children: Vec::new(),
                payload: body.to_vec(),
            }
        };
        nodes.push(node);
    }
    Ok(nodes)
}

fn is_known_container_type(rec_type: u16) -> bool {
    matches!(rec_type, 0xF000..=0xF005 | 0xF11E)
}

/// Maps an MSOSPT shape type ID (`OfficeArtFSP` `rh.recInstance`) to a DrawingML `<a:prstGeom>` preset name.
pub fn msospt_to_drawingml_preset(shape_type: u16) -> &'static str {
    match shape_type {
        1 | 75 | 202 => "rect",
        2 => "roundRect",
        3 => "ellipse",
        4 => "diamond",
        5 => "triangle",
        6 => "rtTriangle",
        7 => "parallelogram",
        8 => "trapezoid",
        9 => "hexagon",
        10 => "octagon",
        11 => "plus",
        12 => "star5",
        13 => "rightArrow",
        15 => "homePlate",
        16 => "cube",
        17 => "wedgeRoundRectCallout",
        19 => "arc",
        20 | 32 => "line",
        21 => "plaque",
        22 => "can",
        23 => "donut",
        33 => "bentConnector2",
        34 => "bentConnector3",
        35 => "bentConnector4",
        36 => "bentConnector5",
        38 => "curvedConnector3",
        55 => "chevron",
        56 => "pentagon",
        57 => "noSmoking",
        58 => "star8",
        59 => "star16",
        60 => "star32",
        61 => "wedgeRectCallout",
        62 => "wedgeRoundRectCallout",
        63 => "wedgeEllipseCallout",
        64 => "wave",
        65 => "foldedCorner",
        66 => "leftArrow",
        67 => "downArrow",
        68 => "upArrow",
        69 => "leftRightArrow",
        70 => "upDownArrow",
        71 => "irregularSeal1",
        72 => "irregularSeal2",
        73 => "lightningBolt",
        74 => "heart",
        76 => "quadArrow",
        77 => "leftArrowCallout",
        78 => "rightArrowCallout",
        79 => "upArrowCallout",
        80 => "downArrowCallout",
        84 => "bevel",
        85 => "leftBracket",
        86 => "rightBracket",
        87 => "leftBrace",
        88 => "rightBrace",
        96 => "smileyFace",
        97 => "verticalScroll",
        98 => "horizontalScroll",
        106 => "cloudCallout",
        109 => "flowChartProcess",
        110 => "flowChartDecision",
        111 => "flowChartInputOutput",
        112 => "flowChartPredefinedProcess",
        114 => "flowChartDocument",
        115 => "flowChartMultidocument",
        116 => "flowChartTerminator",
        120 => "flowChartConnector",
        183 => "sun",
        184 => "moon",
        185 => "bracketPair",
        186 => "bracePair",
        187 => "star4",
        188 => "doubleWave",
        _ => "rect",
    }
}

/// Decodes an `OfficeArtFSP` (`0xF00A`) record payload and instance into `EscherShapeFlags`.
pub fn decode_escher_fsp(instance: u16, payload: &[u8]) -> Option<EscherShapeFlags> {
    if payload.len() < 8 {
        return None;
    }
    let spid = r_u32(payload, 0)?;
    let grf = r_u32(payload, 4)?;
    Some(EscherShapeFlags {
        spid,
        shape_type: instance,
        is_group: (grf & 0x0001) != 0,
        is_child: (grf & 0x0002) != 0,
        is_patriarch: (grf & 0x0004) != 0,
        is_deleted: (grf & 0x0008) != 0,
        is_ole_shape: (grf & 0x0010) != 0,
        flip_h: (grf & 0x0040) != 0,
        flip_v: (grf & 0x0080) != 0,
        is_connector: (grf & 0x0100) != 0,
        has_anchor: (grf & 0x0200) != 0,
        is_background: (grf & 0x0400) != 0,
        has_shape_type: (grf & 0x0800) != 0,
    })
}

/// Decodes an `OfficeArtFOPT` (`0xF00B` / `0xF121` / `0xF122`) property table with bounded counts.
pub fn decode_escher_fopt(
    prop_count: usize,
    payload: &[u8],
    limits: EscherLimits,
) -> Vec<EscherOptProp> {
    let capped = prop_count.min(limits.max_properties);
    let table_bytes = capped.saturating_mul(6);
    if table_bytes > payload.len() {
        return Vec::new();
    }
    let mut complex_pos = table_bytes;
    let mut out = Vec::with_capacity(capped);
    for i in 0..capped {
        let raw_id = r_u16(payload, i * 6).unwrap_or(0);
        let value = r_u32(payload, i * 6 + 2).unwrap_or(0);
        let pid = raw_id & 0x3FFF;
        let is_blip_id = (raw_id & 0x4000) != 0;
        let is_complex = (raw_id & 0x8000) != 0;
        let complex_data = if is_complex {
            let sz = value as usize;
            if complex_pos.saturating_add(sz) <= payload.len() {
                let slice = payload[complex_pos..complex_pos + sz].to_vec();
                complex_pos += sz;
                slice
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        out.push(EscherOptProp {
            pid,
            is_blip_id,
            is_complex,
            value,
            complex_data,
        });
    }
    out
}

/// Decodes an `OfficeArtFBSE` (`0xF007`) BLIP store entry header.
pub fn decode_escher_fbse(payload: &[u8]) -> Option<EscherBlipStoreEntry> {
    if payload.len() < 36 {
        return None;
    }
    let mut uid_md4 = [0u8; 16];
    uid_md4.copy_from_slice(&payload[2..18]);
    let tag = r_u16(payload, 18)?;
    let size_bytes = r_u32(payload, 20)?;
    let ref_count = r_u32(payload, 24)?;
    let delay_offset = r_u32(payload, 28)?;
    let usage = payload[32];
    let cb_name = payload[33] as usize;
    let name = if cb_name > 0 && 36 + cb_name <= payload.len() {
        decode_utf16le_trimmed(&payload[36..36 + cb_name])
    } else {
        None
    };
    Some(EscherBlipStoreEntry {
        win32_type: payload[0],
        mac_type: payload[1],
        uid_md4,
        tag,
        size_bytes,
        ref_count,
        delay_offset,
        usage,
        name,
    })
}

/// Extracts all resolved shapes from a parsed Escher record forest.
pub fn extract_resolved_shapes(
    nodes: &[EscherNode],
    limits: EscherLimits,
) -> Vec<ResolvedEscherShape> {
    let mut out = Vec::new();
    collect_shapes_recursive(nodes, limits, &mut out, 0);
    out
}

fn collect_shapes_recursive(
    nodes: &[EscherNode],
    limits: EscherLimits,
    out: &mut Vec<ResolvedEscherShape>,
    depth: u8,
) {
    if depth > limits.max_depth || out.len() >= limits.max_records {
        return;
    }
    for n in nodes {
        if n.header.record_type == 0xF004 {
            if let Some(shape) = resolve_sp_container_node(n, limits) {
                out.push(shape);
            }
        } else if !n.children.is_empty() {
            collect_shapes_recursive(&n.children, limits, out, depth + 1);
        }
    }
}

fn resolve_sp_container_node(
    node: &EscherNode,
    limits: EscherLimits,
) -> Option<ResolvedEscherShape> {
    let mut shape = ResolvedEscherShape {
        preset_geom: "rect",
        fill_enabled: true,
        line_enabled: true,
        line_width_emu: 9525,
        ..ResolvedEscherShape::default()
    };
    let mut has_fsp = false;
    for child in &node.children {
        match child.header.record_type {
            0xF00A => {
                if let Some(flags) = decode_escher_fsp(child.header.instance, &child.payload) {
                    shape.preset_geom = msospt_to_drawingml_preset(flags.shape_type);
                    shape.flags = flags;
                    has_fsp = true;
                }
            }
            0xF00B | 0xF121 | 0xF122 => {
                let props =
                    decode_escher_fopt(child.header.instance as usize, &child.payload, limits);
                for prop in props {
                    apply_opt_prop(&mut shape, &prop);
                }
            }
            0xF00F if child.payload.len() >= 16 => {
                shape.rect = Some(EscherRect {
                    left: r_i32(&child.payload, 0).unwrap_or(0),
                    top: r_i32(&child.payload, 4).unwrap_or(0),
                    right: r_i32(&child.payload, 8).unwrap_or(0),
                    bottom: r_i32(&child.payload, 12).unwrap_or(0),
                });
            }
            0xF00D if child.payload.len() >= 4 => {
                shape.client_textbox_id = r_u32(&child.payload, 0);
            }
            _ => {}
        }
    }
    if has_fsp && !shape.flags.is_deleted {
        Some(shape)
    } else {
        None
    }
}

fn apply_opt_prop(shape: &mut ResolvedEscherShape, prop: &EscherOptProp) {
    match prop.pid {
        0x0004 => {
            let deg_16_16 = prop.value as i32;
            shape.rotation_60k_deg = ((deg_16_16 as i64) * 60_000 / 65_536) as i32;
        }
        0x0100 => shape.crop_top_16_16 = prop.value as i32,
        0x0101 => shape.crop_bottom_16_16 = prop.value as i32,
        0x0102 => shape.crop_left_16_16 = prop.value as i32,
        0x0103 => shape.crop_right_16_16 = prop.value as i32,
        0x0104 => shape.blip_id = Some(prop.value),
        0x0181 => shape.fill_color_hex = decode_officeart_colorref(prop.value),
        0x01BF => {
            let f_use_filled = (prop.value & 0x0010_0000) != 0;
            if f_use_filled {
                shape.fill_enabled = (prop.value & 0x0000_0010) != 0;
            }
        }
        0x01C0 => shape.line_color_hex = decode_officeart_colorref(prop.value),
        0x01CB => shape.line_width_emu = (prop.value as i32).clamp(0, 2_000_000),
        0x01FF => {
            let f_use_line = (prop.value & 0x0008_0000) != 0;
            if f_use_line {
                shape.line_enabled = (prop.value & 0x0000_0008) != 0;
            }
        }
        0x0380 => shape.shape_name = decode_utf16le_trimmed(&prop.complex_data),
        0x0381 => shape.alt_text = decode_utf16le_trimmed(&prop.complex_data),
        0x0382 => shape.hyperlink_hint = decode_utf16le_trimmed(&prop.complex_data),
        _ => {}
    }
}

/// Decodes an OfficeArt `COLORREF` (`0x00BBGGRR` or palette flag) into a 6-digit uppercase RGB hex string.
pub fn decode_officeart_colorref(raw: u32) -> Option<String> {
    let flag = (raw >> 24) & 0xFF;
    if flag != 0 && flag != 0x02 {
        return None;
    }
    let r = (raw & 0xFF) as u8;
    let g = ((raw >> 8) & 0xFF) as u8;
    let b = ((raw >> 16) & 0xFF) as u8;
    Some(format!("{:02X}{:02X}{:02X}", r, g, b))
}

fn decode_utf16le_trimmed(bytes: &[u8]) -> Option<String> {
    let mut u16s = Vec::with_capacity(bytes.len() / 2);
    let mut pos = 0usize;
    while pos + 1 < bytes.len() {
        let u = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]);
        if u == 0 {
            break;
        }
        u16s.push(u);
        pos += 2;
    }
    let s = String::from_utf16_lossy(&u16s).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Emits a DrawingML `<w:drawing>` snippet for a resolved OfficeArt shape (inline or anchored).
pub fn emit_drawingml_for_shape(
    shape: &ResolvedEscherShape,
    doc_pr_id: usize,
    rel_embed_id: Option<&str>,
    anchored_wrap: Option<u8>,
) -> String {
    let (cx, cy) = shape
        .rect
        .map(|r| r.extents_emu())
        .unwrap_or((1_828_800, 1_371_600));
    let name = escape_xml_attr(shape.shape_name.as_deref().unwrap_or("Shape"));
    let descr_attr = match shape.alt_text.as_deref() {
        Some(a) if !a.is_empty() => format!(" descr=\"{}\"", escape_xml_attr(a)),
        _ => String::new(),
    };
    let xfrm_attr = build_xfrm_attrs(shape);
    let graphic_xml = match rel_embed_id {
        Some(rid) => {
            build_pic_graphic_xml(doc_pr_id, &name, rid, cx, cy, &xfrm_attr, shape.preset_geom)
        }
        None => build_wps_shape_xml(cx, cy, &xfrm_attr, shape),
    };

    if let Some(wrap_code) = anchored_wrap {
        let wrap_xml = match wrap_code {
            1 => "<wp:wrapTopAndBottom/>",
            2 => "<wp:wrapSquare wrapText=\"bothSides\"/>",
            4 => "<wp:wrapTight wrapText=\"bothSides\"/>",
            _ => "<wp:wrapNone/>",
        };
        format!(
            "<w:drawing><wp:anchor distT=\"0\" distB=\"0\" distL=\"114300\" distR=\"114300\" simplePos=\"0\" relativeHeight=\"251658240\" behindDoc=\"0\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\"><wp:simplePos x=\"0\" y=\"0\"/><wp:extent cx=\"{cx}\" cy=\"{cy}\"/>{wrap_xml}<wp:docPr id=\"{doc_pr_id}\" name=\"{name}\"{descr_attr}/>{graphic_xml}</wp:anchor></w:drawing>"
        )
    } else {
        format!(
            "<w:drawing><wp:inline><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{doc_pr_id}\" name=\"{name}\"{descr_attr}/>{graphic_xml}</wp:inline></w:drawing>"
        )
    }
}

fn build_xfrm_attrs(shape: &ResolvedEscherShape) -> String {
    let mut s = String::new();
    if shape.rotation_60k_deg != 0 {
        s.push_str(&format!(" rot=\"{}\"", shape.rotation_60k_deg));
    }
    if shape.flags.flip_h {
        s.push_str(" flipH=\"1\"");
    }
    if shape.flags.flip_v {
        s.push_str(" flipV=\"1\"");
    }
    s
}

fn build_pic_graphic_xml(
    doc_pr_id: usize,
    name: &str,
    rid: &str,
    cx: i64,
    cy: i64,
    xfrm_attr: &str,
    preset: &str,
) -> String {
    format!(
        "<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"{doc_pr_id}\" name=\"{name}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm{xfrm_attr}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"{preset}\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>"
    )
}

fn build_wps_shape_xml(cx: i64, cy: i64, xfrm_attr: &str, shape: &ResolvedEscherShape) -> String {
    let fill_xml = if !shape.fill_enabled {
        "<a:noFill/>".to_string()
    } else if let Some(hex) = &shape.fill_color_hex {
        format!("<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>", hex)
    } else {
        String::new()
    };
    let line_xml = if !shape.line_enabled {
        "<a:ln><a:noFill/></a:ln>".to_string()
    } else if let Some(hex) = &shape.line_color_hex {
        format!(
            "<a:ln w=\"{}\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill></a:ln>",
            shape.line_width_emu.max(12700),
            hex
        )
    } else {
        String::new()
    };
    format!(
        "<a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\"><a:spPr><a:xfrm{xfrm_attr}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>{fill_xml}{line_xml}</a:spPr></a:graphicData></a:graphic>",
        shape.preset_geom
    )
}

fn escape_xml_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) >= 0x20 => out.push(c),
            _ => {}
        }
    }
    out
}
