// SPDX-License-Identifier: MIT OR Apache-2.0
//! Incremental structural DOM diff, reversible patch application, Merkle subtree hashing,
//! and three-way merge conflict resolution for OOXML trees.

use std::collections::BTreeMap;

use crate::{XmlElement, XmlError, XmlNode};

/// Bottom-up 64-bit Merkle structural fingerprint for fast O(1) identical-subtree short-circuiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeFingerprint(pub u64);

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

#[inline]
fn fnv_mix_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(FNV_PRIME);
    }
    h
}

#[inline]
fn fnv_mix_u64(h: u64, v: u64) -> u64 {
    fnv_mix_bytes(h, &v.to_le_bytes())
}

/// Computes a deterministic structural fingerprint of an `XmlNode`.
pub(crate) fn fingerprint_node(node: &XmlNode) -> NodeFingerprint {
    match node {
        XmlNode::Text(t) => {
            let h = fnv_mix_bytes(FNV_OFFSET ^ 0x54, t.as_bytes());
            NodeFingerprint(h)
        }
        XmlNode::Element(el) => fingerprint_element(el),
    }
}

/// Computes a deterministic structural fingerprint of an `XmlElement` and all descendants.
pub fn fingerprint_element(el: &XmlElement) -> NodeFingerprint {
    let mut h = fnv_mix_bytes(FNV_OFFSET ^ 0x45, el.qname.as_bytes());
    h = fnv_mix_u64(h, el.attrs.len() as u64);
    for (k, v) in &el.attrs {
        h = fnv_mix_bytes(h, k.as_bytes());
        h = fnv_mix_bytes(h, &[0xFF]);
        h = fnv_mix_bytes(h, v.as_bytes());
        h = fnv_mix_bytes(h, &[0xFE]);
    }
    h = fnv_mix_u64(h, el.children.len() as u64);
    for child in &el.children {
        h = fnv_mix_u64(h, fingerprint_node(child).0);
    }
    NodeFingerprint(h)
}

/// Reversible structural edit operation addressed by an index path from the root element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StructuralDiffOp {
    SetAttr {
        path: Vec<usize>,
        name: String,
        old_value: Option<String>,
        new_value: String,
    },
    RemoveAttr {
        path: Vec<usize>,
        name: String,
        old_value: String,
    },
    InsertChild {
        path: Vec<usize>,
        index: usize,
        node: XmlNode,
    },
    DeleteChild {
        path: Vec<usize>,
        index: usize,
        old_node: XmlNode,
    },
    ReplaceChild {
        path: Vec<usize>,
        index: usize,
        old_node: XmlNode,
        new_node: XmlNode,
    },
}

impl StructuralDiffOp {
    /// Returns the inverse operation that undoes `self`.
    pub fn invert(&self) -> Self {
        match self {
            Self::SetAttr {
                path,
                name,
                old_value,
                new_value,
            } => match old_value {
                Some(prev) => Self::SetAttr {
                    path: path.clone(),
                    name: name.clone(),
                    old_value: Some(new_value.clone()),
                    new_value: prev.clone(),
                },
                None => Self::RemoveAttr {
                    path: path.clone(),
                    name: name.clone(),
                    old_value: new_value.clone(),
                },
            },
            Self::RemoveAttr {
                path,
                name,
                old_value,
            } => Self::SetAttr {
                path: path.clone(),
                name: name.clone(),
                old_value: None,
                new_value: old_value.clone(),
            },
            Self::InsertChild { path, index, node } => Self::DeleteChild {
                path: path.clone(),
                index: *index,
                old_node: node.clone(),
            },
            Self::DeleteChild {
                path,
                index,
                old_node,
            } => Self::InsertChild {
                path: path.clone(),
                index: *index,
                node: old_node.clone(),
            },
            Self::ReplaceChild {
                path,
                index,
                old_node,
                new_node,
            } => Self::ReplaceChild {
                path: path.clone(),
                index: *index,
                old_node: new_node.clone(),
                new_node: old_node.clone(),
            },
        }
    }

    /// Returns the target path of the element mutated by this operation.
    pub fn target_path(&self) -> &[usize] {
        match self {
            Self::SetAttr { path, .. }
            | Self::RemoveAttr { path, .. }
            | Self::InsertChild { path, .. }
            | Self::DeleteChild { path, .. }
            | Self::ReplaceChild { path, .. } => path,
        }
    }
}

/// Ordered sequence of reversible structural edits transforming one XML tree into another.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructuralPatchSet {
    pub ops: Vec<StructuralDiffOp>,
}

impl StructuralPatchSet {
    /// Returns an inverted patch set that reverts every operation in reverse order.
    pub fn invert(&self) -> Self {
        Self {
            ops: self
                .ops
                .iter()
                .rev()
                .map(StructuralDiffOp::invert)
                .collect(),
        }
    }

    /// Applies this patch set in place to `root`, returning an error on path or bounds mismatch.
    pub fn apply(&self, root: &mut XmlElement) -> Result<(), XmlError> {
        for op in &self.ops {
            apply_single_op(root, op)?;
        }
        Ok(())
    }
}

/// Computes a minimal structural patch set transforming `before` into `after`.
pub fn diff_xml_elements(before: &XmlElement, after: &XmlElement) -> StructuralPatchSet {
    let mut ops = Vec::new();
    let mut path = Vec::new();
    if fingerprint_element(before) == fingerprint_element(after) && before == after {
        return StructuralPatchSet { ops };
    }
    diff_element_recursive(before, after, &mut path, &mut ops);
    StructuralPatchSet { ops }
}

fn diff_element_recursive(
    before: &XmlElement,
    after: &XmlElement,
    path: &mut Vec<usize>,
    ops: &mut Vec<StructuralDiffOp>,
) {
    diff_attrs(before, after, path, ops);
    diff_children_aligned(&before.children, &after.children, path, ops);
}

fn diff_attrs(
    before: &XmlElement,
    after: &XmlElement,
    path: &[usize],
    ops: &mut Vec<StructuralDiffOp>,
) {
    let before_map: BTreeMap<&str, &str> = before
        .attrs
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let after_map: BTreeMap<&str, &str> = after
        .attrs
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();

    for (k, v) in &before_map {
        if !after_map.contains_key(k) {
            ops.push(StructuralDiffOp::RemoveAttr {
                path: path.to_vec(),
                name: (*k).to_string(),
                old_value: (*v).to_string(),
            });
        }
    }
    for (k, new_v) in &after_map {
        match before_map.get(k) {
            Some(old_v) if old_v == new_v => {}
            Some(old_v) => ops.push(StructuralDiffOp::SetAttr {
                path: path.to_vec(),
                name: (*k).to_string(),
                old_value: Some((*old_v).to_string()),
                new_value: (*new_v).to_string(),
            }),
            None => ops.push(StructuralDiffOp::SetAttr {
                path: path.to_vec(),
                name: (*k).to_string(),
                old_value: None,
                new_value: (*new_v).to_string(),
            }),
        }
    }
}

fn diff_children_aligned(
    before: &[XmlNode],
    after: &[XmlNode],
    path: &mut Vec<usize>,
    ops: &mut Vec<StructuralDiffOp>,
) {
    let fp_b: Vec<NodeFingerprint> = before.iter().map(fingerprint_node).collect();
    let fp_a: Vec<NodeFingerprint> = after.iter().map(fingerprint_node).collect();

    let mut prefix = 0usize;
    while prefix < before.len()
        && prefix < after.len()
        && fp_b[prefix] == fp_a[prefix]
        && before[prefix] == after[prefix]
    {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while prefix + suffix < before.len()
        && prefix + suffix < after.len()
        && fp_b[before.len() - 1 - suffix] == fp_a[after.len() - 1 - suffix]
        && before[before.len() - 1 - suffix] == after[after.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let b_mid = &before[prefix..before.len() - suffix];
    let a_mid = &after[prefix..after.len() - suffix];
    let shared = b_mid.len().min(a_mid.len());

    for idx in 0..shared {
        let abs_idx = prefix + idx;
        match (&b_mid[idx], &a_mid[idx]) {
            (XmlNode::Element(be), XmlNode::Element(ae)) if be.qname == ae.qname => {
                path.push(abs_idx);
                diff_element_recursive(be, ae, path, ops);
                path.pop();
            }
            (old_n, new_n) if old_n != new_n => {
                ops.push(StructuralDiffOp::ReplaceChild {
                    path: path.clone(),
                    index: abs_idx,
                    old_node: old_n.clone(),
                    new_node: new_n.clone(),
                });
            }
            _ => {}
        }
    }

    if b_mid.len() > shared {
        for (offset, old_node) in b_mid[shared..].iter().enumerate().rev() {
            ops.push(StructuralDiffOp::DeleteChild {
                path: path.clone(),
                index: prefix + shared + offset,
                old_node: old_node.clone(),
            });
        }
    } else if a_mid.len() > shared {
        for (rel, node) in a_mid[shared..].iter().enumerate() {
            ops.push(StructuralDiffOp::InsertChild {
                path: path.clone(),
                index: prefix + shared + rel,
                node: node.clone(),
            });
        }
    }
}

fn resolve_element_mut<'a>(
    root: &'a mut XmlElement,
    path: &[usize],
) -> Result<&'a mut XmlElement, XmlError> {
    let mut cur = root;
    for &idx in path {
        let child = cur.children.get_mut(idx).ok_or(XmlError::MalformedSyntax(
            "patch path child index out of bounds",
        ))?;
        match child {
            XmlNode::Element(el) => cur = el,
            XmlNode::Text(_) => {
                return Err(XmlError::MalformedSyntax("patch path points to text node"));
            }
        }
    }
    Ok(cur)
}

fn apply_single_op(root: &mut XmlElement, op: &StructuralDiffOp) -> Result<(), XmlError> {
    let target = resolve_element_mut(root, op.target_path())?;
    match op {
        StructuralDiffOp::SetAttr {
            name, new_value, ..
        } => {
            target.set_attr(name.clone(), new_value.clone());
        }
        StructuralDiffOp::RemoveAttr { name, .. } => {
            target.attrs.retain(|(k, _)| k != name);
        }
        StructuralDiffOp::InsertChild { index, node, .. } => {
            if *index > target.children.len() {
                return Err(XmlError::MalformedSyntax("insert index out of bounds"));
            }
            target.children.insert(*index, node.clone());
        }
        StructuralDiffOp::DeleteChild { index, .. } => {
            if *index >= target.children.len() {
                return Err(XmlError::MalformedSyntax("delete index out of bounds"));
            }
            target.children.remove(*index);
        }
        StructuralDiffOp::ReplaceChild {
            index, new_node, ..
        } => {
            let slot = target
                .children
                .get_mut(*index)
                .ok_or(XmlError::MalformedSyntax("replace index out of bounds"))?;
            *slot = new_node.clone();
        }
    }
    Ok(())
}

/// Conflict detected during a three-way structural merge of two concurrent XML patches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeConflict {
    pub path: Vec<usize>,
    pub left_op: StructuralDiffOp,
    pub right_op: StructuralDiffOp,
    pub reason: &'static str,
}

/// Output of a three-way XML merge (`base`, `left`, `right`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreeWayMergeResult {
    pub merged: XmlElement,
    pub conflicts: Vec<MergeConflict>,
}

/// Performs a three-way merge of `left` and `right` against common ancestor `base`.
/// Non-conflicting edits are combined deterministically; conflicting edits keep `left` and record `MergeConflict`.
pub fn merge_three_way_xml(
    base: &XmlElement,
    left: &XmlElement,
    right: &XmlElement,
) -> Result<ThreeWayMergeResult, XmlError> {
    let left_patch = diff_xml_elements(base, left);
    let right_patch = diff_xml_elements(base, right);
    let mut merged = base.clone();
    left_patch.apply(&mut merged)?;

    let mut conflicts = Vec::new();
    for r_op in &right_patch.ops {
        if let Some(l_conflict) = find_conflicting_op(&left_patch.ops, r_op) {
            if l_conflict != r_op {
                conflicts.push(MergeConflict {
                    path: r_op.target_path().to_vec(),
                    left_op: l_conflict.clone(),
                    right_op: r_op.clone(),
                    reason: "concurrent modification of same XML target",
                });
            }
            continue;
        }
        let adjusted = adjust_op_for_prior_edits(&left_patch.ops, r_op);
        apply_single_op(&mut merged, &adjusted)?;
    }

    Ok(ThreeWayMergeResult { merged, conflicts })
}

fn find_conflicting_op<'a>(
    left_ops: &'a [StructuralDiffOp],
    right_op: &StructuralDiffOp,
) -> Option<&'a StructuralDiffOp> {
    left_ops.iter().find(|l_op| ops_conflict(l_op, right_op))
}

fn ops_conflict(a: &StructuralDiffOp, b: &StructuralDiffOp) -> bool {
    if a.target_path() != b.target_path() {
        return false;
    }
    match (a, b) {
        (
            StructuralDiffOp::SetAttr { name: n1, .. }
            | StructuralDiffOp::RemoveAttr { name: n1, .. },
            StructuralDiffOp::SetAttr { name: n2, .. }
            | StructuralDiffOp::RemoveAttr { name: n2, .. },
        ) => n1 == n2,
        (
            StructuralDiffOp::ReplaceChild { index: i1, .. }
            | StructuralDiffOp::DeleteChild { index: i1, .. },
            StructuralDiffOp::ReplaceChild { index: i2, .. }
            | StructuralDiffOp::DeleteChild { index: i2, .. },
        ) => i1 == i2,
        (
            StructuralDiffOp::InsertChild { index: i1, .. },
            StructuralDiffOp::InsertChild { index: i2, .. },
        ) => i1 == i2,
        _ => false,
    }
}

fn adjust_op_for_prior_edits(
    left_ops: &[StructuralDiffOp],
    right_op: &StructuralDiffOp,
) -> StructuralDiffOp {
    let mut op = right_op.clone();
    let shift: isize = left_ops
        .iter()
        .filter(|l| l.target_path() == right_op.target_path())
        .map(|l| match (l, right_op) {
            (
                StructuralDiffOp::InsertChild { index: li, .. },
                StructuralDiffOp::InsertChild { index: ri, .. }
                | StructuralDiffOp::DeleteChild { index: ri, .. }
                | StructuralDiffOp::ReplaceChild { index: ri, .. },
            ) if li <= ri => 1,
            (
                StructuralDiffOp::DeleteChild { index: li, .. },
                StructuralDiffOp::InsertChild { index: ri, .. }
                | StructuralDiffOp::DeleteChild { index: ri, .. }
                | StructuralDiffOp::ReplaceChild { index: ri, .. },
            ) if li < ri => -1,
            _ => 0,
        })
        .sum();
    match &mut op {
        StructuralDiffOp::InsertChild { index, .. }
        | StructuralDiffOp::DeleteChild { index, .. }
        | StructuralDiffOp::ReplaceChild { index, .. } => {
            *index = (*index as isize + shift).max(0) as usize;
        }
        _ => {}
    }
    op
}
