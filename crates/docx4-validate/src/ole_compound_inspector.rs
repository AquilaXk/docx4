use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use std::collections::BTreeSet;

const CFB_SIG: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const FREESECT: u32 = 0xFFFF_FFFF;
const FATSECT: u32 = 0xFFFF_FFFD;
const DIFSECT: u32 = 0xFFFF_FFFC;
const NOSTREAM: u32 = 0xFFFF_FFFF;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfbDeepInspection {
    pub major_version: u16,
    pub sector_size: usize,
    pub fat_sector_count: u32,
    pub directory_entries_count: usize,
    pub stream_names: Vec<String>,
    pub has_encrypted_package: bool,
    pub has_word_document_stream: bool,
    pub has_vba_storage: bool,
    pub rb_tree_order_valid: bool,
}

pub fn inspect_cfb_binary_deep(bytes: &[u8]) -> Result<CfbDeepInspection, &'static str> {
    if bytes.len() < 512 || bytes[0..8] != CFB_SIG {
        return Err("missing 8-byte [MS-CFB] header signature");
    }

    let major = u16::from_le_bytes([bytes[26], bytes[27]]);
    let byte_order = u16::from_le_bytes([bytes[28], bytes[29]]);
    let sec_shift = u16::from_le_bytes([bytes[30], bytes[31]]);
    let mini_shift = u16::from_le_bytes([bytes[32], bytes[33]]);

    if !matches!(major, 3 | 4) || byte_order != 0xFFFE {
        return Err("unsupported CFB major version or byte order");
    }
    if (major == 3 && sec_shift != 9) || (major == 4 && sec_shift != 12) || mini_shift != 6 {
        return Err("invalid CFB sector shift or mini-sector shift");
    }

    let sector_size = 1usize << (sec_shift as usize);
    let fat_sector_count = u32::from_le_bytes([bytes[44], bytes[45], bytes[46], bytes[47]]);
    let first_dir_sec = u32::from_le_bytes([bytes[48], bytes[49], bytes[50], bytes[51]]);

    let total_file_sectors = (bytes.len().saturating_sub(512)) / sector_size;
    let mut difat = Vec::with_capacity(109);
    for i in 0..109 {
        let pos = 76 + i * 4;
        let sid = u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
        if sid != FREESECT && sid != ENDOFCHAIN {
            if (sid as usize) >= total_file_sectors {
                return Err("CFB header DIFAT entry points past EOF");
            }
            difat.push(sid);
        }
    }

    let mut fat: Vec<u32> = Vec::with_capacity(difat.len() * (sector_size / 4));
    for &fsid in &difat {
        let off = 512 + (fsid as usize) * sector_size;
        if off + sector_size > bytes.len() {
            return Err("CFB FAT sector truncated");
        }
        for k in 0..(sector_size / 4) {
            let p = off + k * 4;
            fat.push(u32::from_le_bytes([
                bytes[p],
                bytes[p + 1],
                bytes[p + 2],
                bytes[p + 3],
            ]));
        }
    }

    let dir_chain = walk_fat_chain(first_dir_sec, &fat, total_file_sectors)?;
    let mut dir_bytes = Vec::with_capacity(dir_chain.len() * sector_size);
    for sid in dir_chain {
        let off = 512 + (sid as usize) * sector_size;
        if off + sector_size <= bytes.len() {
            dir_bytes.extend_from_slice(&bytes[off..off + sector_size]);
        }
    }

    let entry_count = dir_bytes.len() / 128;
    let mut stream_names = Vec::new();
    let mut parsed_entries: Vec<(Vec<u16>, u8, u32, u32, u32)> = Vec::with_capacity(entry_count);

    for idx in 0..entry_count {
        let e = &dir_bytes[idx * 128..(idx + 1) * 128];
        let name_cb = u16::from_le_bytes([e[64], e[65]]) as usize;
        let obj_type = e[66];
        if obj_type == 0 || !(2..=64).contains(&name_cb) {
            parsed_entries.push((Vec::new(), 0, NOSTREAM, NOSTREAM, NOSTREAM));
            continue;
        }
        let u16_len = (name_cb / 2).saturating_sub(1);
        let mut utf16 = Vec::with_capacity(u16_len);
        for c_i in 0..u16_len {
            utf16.push(u16::from_le_bytes([e[c_i * 2], e[c_i * 2 + 1]]));
        }
        let left_sib = u32::from_le_bytes([e[68], e[69], e[70], e[71]]);
        let right_sib = u32::from_le_bytes([e[72], e[73], e[74], e[75]]);
        let child_id = u32::from_le_bytes([e[76], e[77], e[78], e[79]]);

        let decoded = String::from_utf16_lossy(&utf16);
        stream_names.push(decoded);
        parsed_entries.push((utf16, obj_type, left_sib, right_sib, child_id));
    }

    let rb_ok = verify_cfb_rb_tree_ordering(&parsed_entries);
    let has_enc = stream_names.iter().any(|n| n == "EncryptedPackage")
        && stream_names.iter().any(|n| n == "EncryptionInfo");
    let has_word = stream_names.iter().any(|n| n == "WordDocument");
    let has_vba = stream_names
        .iter()
        .any(|n| n == "VBA" || n == "_VBA_PROJECT");

    Ok(CfbDeepInspection {
        major_version: major,
        sector_size,
        fat_sector_count,
        directory_entries_count: stream_names.len(),
        stream_names,
        has_encrypted_package: has_enc,
        has_word_document_stream: has_word,
        has_vba_storage: has_vba,
        rb_tree_order_valid: rb_ok,
    })
}

fn walk_fat_chain(
    start_sec: u32,
    fat: &[u32],
    max_sectors: usize,
) -> Result<Vec<u32>, &'static str> {
    if start_sec == ENDOFCHAIN || start_sec == FREESECT {
        return Ok(Vec::new());
    }
    let mut chain = Vec::new();
    let mut visited = BTreeSet::new();
    let mut cur = start_sec;

    while cur != ENDOFCHAIN {
        if cur == FREESECT || cur == FATSECT || cur == DIFSECT {
            return Err("CFB FAT chain contains reserved/free sector marker");
        }
        if (cur as usize) >= max_sectors {
            return Err("CFB FAT chain sector index exceeds file bounds");
        }
        if !visited.insert(cur) {
            return Err("cyclic CFB FAT sector chain detected");
        }
        chain.push(cur);
        match fat.get(cur as usize) {
            Some(&nxt) => cur = nxt,
            None => break,
        }
    }
    Ok(chain)
}

pub fn compare_cfb_names(a: &[u16], b: &[u16]) -> std::cmp::Ordering {
    match a.len().cmp(&b.len()) {
        std::cmp::Ordering::Equal => {
            for (&ca, &cb) in a.iter().zip(b.iter()) {
                let ua = uppercase_utf16_unit(ca);
                let ub = uppercase_utf16_unit(cb);
                match ua.cmp(&ub) {
                    std::cmp::Ordering::Equal => continue,
                    non_eq => return non_eq,
                }
            }
            std::cmp::Ordering::Equal
        }
        non_eq => non_eq,
    }
}

fn uppercase_utf16_unit(u: u16) -> u16 {
    if (0x0061..=0x007A).contains(&u) {
        u - 32
    } else {
        u
    }
}

fn verify_cfb_rb_tree_ordering(entries: &[(Vec<u16>, u8, u32, u32, u32)]) -> bool {
    let mut visited = BTreeSet::new();
    for (idx, (_, obj_type, _, _, child_id)) in entries.iter().enumerate() {
        if matches!(obj_type, 1 | 5)
            && *child_id != NOSTREAM
            && !check_bst_node(*child_id as usize, entries, &mut visited, idx)
        {
            return false;
        }
    }
    true
}

fn check_bst_node(
    node_idx: usize,
    entries: &[(Vec<u16>, u8, u32, u32, u32)],
    visited: &mut BTreeSet<usize>,
    _owner: usize,
) -> bool {
    if node_idx >= entries.len() || !visited.insert(node_idx) {
        return false;
    }
    let (ref name, obj_type, left, right, _) = entries[node_idx];
    if obj_type == 0 {
        return false;
    }
    if left != NOSTREAM {
        let li = left as usize;
        if li >= entries.len()
            || compare_cfb_names(&entries[li].0, name) != std::cmp::Ordering::Less
        {
            return false;
        }
        if !check_bst_node(li, entries, visited, _owner) {
            return false;
        }
    }
    if right != NOSTREAM {
        let ri = right as usize;
        if ri >= entries.len()
            || compare_cfb_names(&entries[ri].0, name) != std::cmp::Ordering::Greater
        {
            return false;
        }
        if !check_bst_node(ri, entries, visited, _owner) {
            return false;
        }
    }
    true
}

pub(crate) fn validate_embedded_ole_containers(
    pkg: &OpcPackage,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> Vec<(String, CfbDeepInspection)> {
    let mut results = Vec::new();
    for (part_name, payload) in &pkg.entries {
        let bytes = payload.bytes();
        if bytes.len() >= 8 && bytes[0..8] == CFB_SIG {
            match inspect_cfb_binary_deep(bytes) {
                Ok(info) => {
                    if !info.rb_tree_order_valid && strict_mode {
                        rep.push(
                            "CFB_DIRECTORY_RBTREE_ORDER",
                            WordConformanceTier::Warning,
                            Some(part_name.clone()),
                            "[MS-CFB] §2.6.4 directory sibling BST ordering violation",
                        );
                    }
                    results.push((part_name.clone(), info));
                }
                Err(reason) => {
                    rep.push(
                        "CFB_EMBEDDED_CORRUPT",
                        WordConformanceTier::ContentLoss,
                        Some(part_name.clone()),
                        format!(
                            "embedded CFB part '{}' failed validation: {}",
                            part_name, reason
                        ),
                    );
                }
            }
        }
    }
    results
}
