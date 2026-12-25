use crate::{ValidationReport, WordConformanceTier};

const TAG_IMAGE_WIDTH: u16 = 256;
const TAG_IMAGE_LENGTH: u16 = 257;
const TAG_BITS_PER_SAMPLE: u16 = 258;
const TAG_COMPRESSION: u16 = 259;
const TAG_PHOTOMETRIC: u16 = 262;
const TAG_STRIP_OFFSETS: u16 = 273;
const TAG_SAMPLES_PER_PIXEL: u16 = 277;
const TAG_ROWS_PER_STRIP: u16 = 278;
const TAG_STRIP_BYTE_COUNTS: u16 = 279;
const TAG_TILE_WIDTH: u16 = 322;
const TAG_TILE_LENGTH: u16 = 323;
const TAG_TILE_OFFSETS: u16 = 324;
const TAG_TILE_BYTE_COUNTS: u16 = 325;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TiffVariant {
    Classic32LittleEndian,
    Classic32BigEndian,
    BigTiff64LittleEndian,
    BigTiff64BigEndian,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TiffAdmissionProbe {
    pub variant: TiffVariant,
    pub ifd_count: usize,
    pub width: u64,
    pub height: u64,
    pub compression: u16,
    pub photometric: u16,
    pub samples_per_pixel: u16,
    pub bits_per_sample_first: u16,
    pub is_tiled: bool,
    pub tags_sorted_ascending: bool,
    pub data_ranges_within_stream: bool,
}

#[derive(Clone, Copy)]
struct EndianReader<'a> {
    buf: &'a [u8],
    big_endian: bool,
}

impl<'a> EndianReader<'a> {
    fn read_u16(&self, off: usize) -> Option<u16> {
        if off + 2 > self.buf.len() {
            return None;
        }
        let pair = [self.buf[off], self.buf[off + 1]];
        Some(if self.big_endian {
            u16::from_be_bytes(pair)
        } else {
            u16::from_le_bytes(pair)
        })
    }

    fn read_u32(&self, off: usize) -> Option<u32> {
        if off + 4 > self.buf.len() {
            return None;
        }
        let quad = [
            self.buf[off],
            self.buf[off + 1],
            self.buf[off + 2],
            self.buf[off + 3],
        ];
        Some(if self.big_endian {
            u32::from_be_bytes(quad)
        } else {
            u32::from_le_bytes(quad)
        })
    }

    fn read_u64(&self, off: usize) -> Option<u64> {
        if off + 8 > self.buf.len() {
            return None;
        }
        let oct = [
            self.buf[off],
            self.buf[off + 1],
            self.buf[off + 2],
            self.buf[off + 3],
            self.buf[off + 4],
            self.buf[off + 5],
            self.buf[off + 6],
            self.buf[off + 7],
        ];
        Some(if self.big_endian {
            u64::from_be_bytes(oct)
        } else {
            u64::from_le_bytes(oct)
        })
    }
}

pub fn probe_tiff_or_bigtiff(bytes: &[u8]) -> Result<TiffAdmissionProbe, &'static str> {
    if bytes.len() < 8 {
        return Err("TIFF header shorter than 8 bytes");
    }
    let big_endian = match &bytes[0..2] {
        b"II" => false,
        b"MM" => true,
        _ => return Err("invalid TIFF byte-order mark"),
    };
    let r = EndianReader {
        buf: bytes,
        big_endian,
    };
    let magic = r.read_u16(2).ok_or("truncated TIFF magic")?;
    match magic {
        0x002A => probe_classic_tiff(r, big_endian),
        0x002B => probe_bigtiff_64(r, big_endian),
        _ => Err("unsupported TIFF version magic (expected 42 or 43)"),
    }
}

fn probe_classic_tiff(
    r: EndianReader<'_>,
    big_endian: bool,
) -> Result<TiffAdmissionProbe, &'static str> {
    let variant = if big_endian {
        TiffVariant::Classic32BigEndian
    } else {
        TiffVariant::Classic32LittleEndian
    };
    let mut ifd_off = r.read_u32(4).ok_or("missing IFD0 offset")? as usize;
    if ifd_off == 0 || ifd_off >= r.buf.len() {
        return Err("TIFF IFD0 offset out of bounds");
    }

    let mut probe = TiffAdmissionProbe {
        variant,
        ifd_count: 0,
        width: 0,
        height: 0,
        compression: 1,
        photometric: 2,
        samples_per_pixel: 1,
        bits_per_sample_first: 8,
        is_tiled: false,
        tags_sorted_ascending: true,
        data_ranges_within_stream: true,
    };

    let mut visited = 0usize;
    let mut seen_ifds = Vec::new();
    while ifd_off != 0 && visited < 64 {
        if seen_ifds.contains(&ifd_off) {
            return Err("TIFF IFD pointer cycle detected");
        }
        seen_ifds.push(ifd_off);
        let count = r.read_u16(ifd_off).ok_or("truncated IFD entry count")? as usize;
        let entries_start = ifd_off + 2;
        let next_ptr_pos = entries_start + count * 12;
        if next_ptr_pos + 4 > r.buf.len() {
            return Err("TIFF IFD table extends past EOF");
        }

        let mut prev_tag = 0u16;
        let mut strip_offs = Vec::new();
        let mut strip_lens = Vec::new();

        for idx in 0..count {
            let eoff = entries_start + idx * 12;
            let tag = r.read_u16(eoff).unwrap_or(0);
            let field_type = r.read_u16(eoff + 2).unwrap_or(0);
            let val_count = r.read_u32(eoff + 4).unwrap_or(0) as usize;
            let inline_or_off = eoff + 8;

            if idx > 0 && tag <= prev_tag {
                probe.tags_sorted_ascending = false;
            }
            prev_tag = tag;

            let elem_sz = tiff_type_byte_width(field_type);
            let total_bytes = elem_sz.saturating_mul(val_count);
            if total_bytes > 4 {
                let ext_off = r.read_u32(inline_or_off).unwrap_or(0) as usize;
                if ext_off.saturating_add(total_bytes) > r.buf.len() {
                    probe.data_ranges_within_stream = false;
                }
            }

            if visited == 0 {
                let scalar = read_classic_scalar(r, field_type, val_count, inline_or_off);
                match tag {
                    TAG_IMAGE_WIDTH => probe.width = scalar,
                    TAG_IMAGE_LENGTH => probe.height = scalar,
                    TAG_BITS_PER_SAMPLE => probe.bits_per_sample_first = scalar as u16,
                    TAG_COMPRESSION => probe.compression = scalar as u16,
                    TAG_PHOTOMETRIC => probe.photometric = scalar as u16,
                    TAG_SAMPLES_PER_PIXEL => probe.samples_per_pixel = (scalar as u16).max(1),
                    TAG_TILE_WIDTH | TAG_TILE_LENGTH => probe.is_tiled = true,
                    TAG_STRIP_OFFSETS | TAG_TILE_OFFSETS => {
                        strip_offs = read_classic_u64_list(r, field_type, val_count, inline_or_off);
                    }
                    TAG_STRIP_BYTE_COUNTS | TAG_TILE_BYTE_COUNTS => {
                        strip_lens = read_classic_u64_list(r, field_type, val_count, inline_or_off);
                    }
                    TAG_ROWS_PER_STRIP => {}
                    _ => {}
                }
            }
        }

        if visited == 0 {
            verify_strip_or_tile_ranges(&strip_offs, &strip_lens, r.buf.len(), &mut probe);
        }

        probe.ifd_count += 1;
        visited += 1;
        ifd_off = r.read_u32(next_ptr_pos).unwrap_or(0) as usize;
        if ifd_off >= r.buf.len() {
            if ifd_off != 0 {
                probe.data_ranges_within_stream = false;
            }
            break;
        }
    }

    Ok(probe)
}

fn probe_bigtiff_64(
    r: EndianReader<'_>,
    big_endian: bool,
) -> Result<TiffAdmissionProbe, &'static str> {
    if r.buf.len() < 16 {
        return Err("BigTIFF header shorter than 16 bytes");
    }
    let offset_bytesize = r.read_u16(4).ok_or("truncated BigTIFF offset size")?;
    let reserved = r.read_u16(6).ok_or("truncated BigTIFF reserved word")?;
    if offset_bytesize != 8 || reserved != 0 {
        return Err("malformed BigTIFF header (expected offset_size=8, reserved=0)");
    }

    let variant = if big_endian {
        TiffVariant::BigTiff64BigEndian
    } else {
        TiffVariant::BigTiff64LittleEndian
    };
    let mut ifd_off = r.read_u64(8).ok_or("missing BigTIFF IFD0 offset")? as usize;
    if ifd_off == 0 || ifd_off >= r.buf.len() {
        return Err("BigTIFF IFD0 offset out of bounds");
    }

    let mut probe = TiffAdmissionProbe {
        variant,
        ifd_count: 0,
        width: 0,
        height: 0,
        compression: 1,
        photometric: 2,
        samples_per_pixel: 1,
        bits_per_sample_first: 8,
        is_tiled: false,
        tags_sorted_ascending: true,
        data_ranges_within_stream: true,
    };

    let mut visited = 0usize;
    let mut seen_ifds = Vec::new();
    while ifd_off != 0 && visited < 64 {
        if seen_ifds.contains(&ifd_off) {
            return Err("BigTIFF IFD pointer cycle detected");
        }
        seen_ifds.push(ifd_off);
        let count = r.read_u64(ifd_off).ok_or("truncated BigTIFF entry count")? as usize;
        if count > 65_536 {
            return Err("BigTIFF IFD entry count exceeds safety limit");
        }
        let entries_start = ifd_off + 8;
        let next_ptr_pos = entries_start + count * 20;
        if next_ptr_pos + 8 > r.buf.len() {
            return Err("BigTIFF IFD table extends past EOF");
        }

        let mut prev_tag = 0u16;
        let mut strip_offs = Vec::new();
        let mut strip_lens = Vec::new();

        for idx in 0..count {
            let eoff = entries_start + idx * 20;
            let tag = r.read_u16(eoff).unwrap_or(0);
            let field_type = r.read_u16(eoff + 2).unwrap_or(0);
            let val_count = r.read_u64(eoff + 4).unwrap_or(0) as usize;
            let inline_or_off = eoff + 12;

            if idx > 0 && tag <= prev_tag {
                probe.tags_sorted_ascending = false;
            }
            prev_tag = tag;

            let elem_sz = tiff_type_byte_width(field_type);
            let total_bytes = elem_sz.saturating_mul(val_count);
            if total_bytes > 8 {
                let ext_off = r.read_u64(inline_or_off).unwrap_or(0) as usize;
                if ext_off.saturating_add(total_bytes) > r.buf.len() {
                    probe.data_ranges_within_stream = false;
                }
            }

            if visited == 0 {
                let scalar = read_bigtiff_scalar(r, field_type, val_count, inline_or_off);
                match tag {
                    TAG_IMAGE_WIDTH => probe.width = scalar,
                    TAG_IMAGE_LENGTH => probe.height = scalar,
                    TAG_BITS_PER_SAMPLE => probe.bits_per_sample_first = scalar as u16,
                    TAG_COMPRESSION => probe.compression = scalar as u16,
                    TAG_PHOTOMETRIC => probe.photometric = scalar as u16,
                    TAG_SAMPLES_PER_PIXEL => probe.samples_per_pixel = (scalar as u16).max(1),
                    TAG_TILE_WIDTH | TAG_TILE_LENGTH => probe.is_tiled = true,
                    TAG_STRIP_OFFSETS | TAG_TILE_OFFSETS => {
                        strip_offs = read_bigtiff_u64_list(r, field_type, val_count, inline_or_off);
                    }
                    TAG_STRIP_BYTE_COUNTS | TAG_TILE_BYTE_COUNTS => {
                        strip_lens = read_bigtiff_u64_list(r, field_type, val_count, inline_or_off);
                    }
                    _ => {}
                }
            }
        }

        if visited == 0 {
            verify_strip_or_tile_ranges(&strip_offs, &strip_lens, r.buf.len(), &mut probe);
        }

        probe.ifd_count += 1;
        visited += 1;
        ifd_off = r.read_u64(next_ptr_pos).unwrap_or(0) as usize;
        if ifd_off >= r.buf.len() {
            if ifd_off != 0 {
                probe.data_ranges_within_stream = false;
            }
            break;
        }
    }

    Ok(probe)
}

fn tiff_type_byte_width(field_type: u16) -> usize {
    match field_type {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 | 16 | 17 | 18 => 8,
        _ => 1,
    }
}

fn read_classic_scalar(r: EndianReader<'_>, field_type: u16, count: usize, val_pos: usize) -> u64 {
    let elem_sz = tiff_type_byte_width(field_type);
    let target_off = if elem_sz.saturating_mul(count) <= 4 {
        val_pos
    } else {
        r.read_u32(val_pos).unwrap_or(0) as usize
    };
    match field_type {
        1 => r.buf.get(target_off).copied().unwrap_or(0) as u64,
        3 => r.read_u16(target_off).unwrap_or(0) as u64,
        4 => r.read_u32(target_off).unwrap_or(0) as u64,
        _ => r.read_u32(target_off).unwrap_or(0) as u64,
    }
}

fn read_bigtiff_scalar(r: EndianReader<'_>, field_type: u16, count: usize, val_pos: usize) -> u64 {
    let elem_sz = tiff_type_byte_width(field_type);
    let target_off = if elem_sz.saturating_mul(count) <= 8 {
        val_pos
    } else {
        r.read_u64(val_pos).unwrap_or(0) as usize
    };
    match field_type {
        1 => r.buf.get(target_off).copied().unwrap_or(0) as u64,
        3 => r.read_u16(target_off).unwrap_or(0) as u64,
        4 => r.read_u32(target_off).unwrap_or(0) as u64,
        16 => r.read_u64(target_off).unwrap_or(0),
        _ => r.read_u64(target_off).unwrap_or(0),
    }
}

fn read_classic_u64_list(
    r: EndianReader<'_>,
    field_type: u16,
    count: usize,
    val_pos: usize,
) -> Vec<u64> {
    let capped = count.min(4096);
    let elem_sz = tiff_type_byte_width(field_type);
    let base = if elem_sz.saturating_mul(count) <= 4 {
        val_pos
    } else {
        r.read_u32(val_pos).unwrap_or(0) as usize
    };
    let mut out = Vec::with_capacity(capped);
    for i in 0..capped {
        let off = base + i * elem_sz;
        let v = match field_type {
            3 => r.read_u16(off).unwrap_or(0) as u64,
            _ => r.read_u32(off).unwrap_or(0) as u64,
        };
        out.push(v);
    }
    out
}

fn read_bigtiff_u64_list(
    r: EndianReader<'_>,
    field_type: u16,
    count: usize,
    val_pos: usize,
) -> Vec<u64> {
    let capped = count.min(4096);
    let elem_sz = tiff_type_byte_width(field_type);
    let base = if elem_sz.saturating_mul(count) <= 8 {
        val_pos
    } else {
        r.read_u64(val_pos).unwrap_or(0) as usize
    };
    let mut out = Vec::with_capacity(capped);
    for i in 0..capped {
        let off = base + i * elem_sz;
        let v = match field_type {
            3 => r.read_u16(off).unwrap_or(0) as u64,
            4 => r.read_u32(off).unwrap_or(0) as u64,
            _ => r.read_u64(off).unwrap_or(0),
        };
        out.push(v);
    }
    out
}

fn verify_strip_or_tile_ranges(
    offs: &[u64],
    lens: &[u64],
    stream_len: usize,
    probe: &mut TiffAdmissionProbe,
) {
    if offs.len() != lens.len() {
        probe.data_ranges_within_stream = false;
        return;
    }
    for (&o, &l) in offs.iter().zip(lens.iter()) {
        if o.saturating_add(l) > (stream_len as u64) {
            probe.data_ranges_within_stream = false;
            return;
        }
    }
}

pub fn validate_tiff_media_part(
    part_name: &str,
    bytes: &[u8],
    rep: &mut ValidationReport,
) -> Option<TiffAdmissionProbe> {
    let probe = match probe_tiff_or_bigtiff(bytes) {
        Ok(p) => p,
        Err(reason) => {
            rep.push(
                "MEDIA_TIFF_MALFORMED",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                format!("invalid TIFF/BigTIFF image part: {}", reason),
            );
            return None;
        }
    };

    if probe.width == 0 || probe.height == 0 {
        rep.push(
            "MEDIA_TIFF_ZERO_DIMENSIONS",
            WordConformanceTier::ContentLoss,
            Some(part_name.to_string()),
            format!(
                "TIFF image has zero dimension ({}x{})",
                probe.width, probe.height
            ),
        );
    }

    if matches!(
        probe.variant,
        TiffVariant::BigTiff64LittleEndian | TiffVariant::BigTiff64BigEndian
    ) {
        rep.push(
            "MEDIA_BIGTIFF_COMPAT_WARNING",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "BigTIFF (version 43) requires modern 64-bit imaging codec; older Word builds drop image",
        );
    }

    if !probe.tags_sorted_ascending {
        rep.push(
            "MEDIA_TIFF_UNSORTED_TAGS",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "TIFF IFD directory tags are not sorted in strictly ascending order",
        );
    }

    if !probe.data_ranges_within_stream {
        rep.push(
            "MEDIA_TIFF_TRUNCATED_STRIPS",
            WordConformanceTier::ContentLoss,
            Some(part_name.to_string()),
            "TIFF strip/tile data offsets exceed part stream length",
        );
    }

    let supported_comp = matches!(
        probe.compression,
        1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 32773 | 32946
    );
    if !supported_comp {
        rep.push(
            "MEDIA_TIFF_UNSUPPORTED_COMPRESSION",
            WordConformanceTier::ContentLoss,
            Some(part_name.to_string()),
            format!("unsupported TIFF Compression tag {}", probe.compression),
        );
    }

    Some(probe)
}
