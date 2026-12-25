// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{XmlElement, XmlNode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomEditOp {
    SetAttribute {
        path: Vec<usize>,
        name: String,
        value: String,
    },
    RemoveAttribute {
        path: Vec<usize>,
        name: String,
    },
    ReplaceText {
        path: Vec<usize>,
        text: String,
    },
    InsertChild {
        parent_path: Vec<usize>,
        index: usize,
        element: XmlElement,
    },
    RemoveChild {
        parent_path: Vec<usize>,
        index: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlTreeStats {
    pub element_count: usize,
    pub text_node_count: usize,
    pub attribute_count: usize,
    pub max_depth: usize,
    pub total_text_bytes: usize,
}

pub fn measure_xml_tree_stats(root: &XmlElement) -> XmlTreeStats {
    let mut stats = XmlTreeStats {
        element_count: 0,
        text_node_count: 0,
        attribute_count: 0,
        max_depth: 0,
        total_text_bytes: 0,
    };
    walk_stats(root, 1, &mut stats);
    stats
}

fn walk_stats(el: &XmlElement, depth: usize, stats: &mut XmlTreeStats) {
    stats.element_count += 1;
    stats.attribute_count += el.attrs.len();
    if depth > stats.max_depth {
        stats.max_depth = depth;
    }
    for ch in &el.children {
        match ch {
            XmlNode::Element(ce) => walk_stats(ce, depth + 1, stats),
            XmlNode::Text(t) => {
                stats.text_node_count += 1;
                stats.total_text_bytes += t.len();
            }
        }
    }
}

pub fn resolve_element_at_path<'a>(root: &'a XmlElement, path: &[usize]) -> Option<&'a XmlElement> {
    let mut cur = root;
    for &idx in path {
        cur = cur.child_elements().nth(idx)?;
    }
    Some(cur)
}

pub fn resolve_element_at_path_mut<'a>(
    root: &'a mut XmlElement,
    path: &[usize],
) -> Option<&'a mut XmlElement> {
    let mut cur = root;
    for &want_el_idx in path {
        let mut seen = 0usize;
        let mut found_pos = None;
        for (raw_idx, node) in cur.children.iter().enumerate() {
            if matches!(node, XmlNode::Element(_)) {
                if seen == want_el_idx {
                    found_pos = Some(raw_idx);
                    break;
                }
                seen += 1;
            }
        }
        let pos = found_pos?;
        cur = match &mut cur.children[pos] {
            XmlNode::Element(e) => e,
            XmlNode::Text(_) => return None,
        };
    }
    Some(cur)
}

pub fn apply_dom_edit(root: &mut XmlElement, op: DomEditOp) -> bool {
    match op {
        DomEditOp::SetAttribute { path, name, value } => {
            if let Some(target) = resolve_element_at_path_mut(root, &path) {
                target.set_attr(name, value);
                true
            } else {
                false
            }
        }
        DomEditOp::RemoveAttribute { path, name } => {
            if let Some(target) = resolve_element_at_path_mut(root, &path) {
                let before = target.attrs.len();
                target.attrs.retain(|(k, _)| k != &name);
                target.attrs.len() != before
            } else {
                false
            }
        }
        DomEditOp::ReplaceText { path, text } => {
            if let Some(target) = resolve_element_at_path_mut(root, &path) {
                target.children.retain(|n| matches!(n, XmlNode::Element(_)));
                if !text.is_empty() {
                    target.children.push(XmlNode::Text(text));
                }
                true
            } else {
                false
            }
        }
        DomEditOp::InsertChild {
            parent_path,
            index,
            element,
        } => {
            if let Some(parent) = resolve_element_at_path_mut(root, &parent_path) {
                let clamped = index.min(parent.children.len());
                parent.children.insert(clamped, XmlNode::Element(element));
                true
            } else {
                false
            }
        }
        DomEditOp::RemoveChild { parent_path, index } => {
            if let Some(parent) = resolve_element_at_path_mut(root, &parent_path) {
                let mut seen = 0usize;
                let mut remove_at = None;
                for (raw_idx, n) in parent.children.iter().enumerate() {
                    if matches!(n, XmlNode::Element(_)) {
                        if seen == index {
                            remove_at = Some(raw_idx);
                            break;
                        }
                        seen += 1;
                    }
                }
                if let Some(pos) = remove_at {
                    parent.children.remove(pos);
                    return true;
                }
                false
            } else {
                false
            }
        }
    }
}

pub fn diff_xml_elements(old_root: &XmlElement, new_root: &XmlElement) -> Vec<DomEditOp> {
    let mut ops = Vec::new();
    let mut path = Vec::new();
    diff_recursive(old_root, new_root, &mut path, &mut ops);
    ops
}

fn diff_recursive(
    old_el: &XmlElement,
    new_el: &XmlElement,
    path: &mut Vec<usize>,
    ops: &mut Vec<DomEditOp>,
) {
    for (ok, _) in &old_el.attrs {
        if new_el.attr(ok).is_none() {
            ops.push(DomEditOp::RemoveAttribute {
                path: path.clone(),
                name: ok.clone(),
            });
        }
    }
    for (nk, nv) in &new_el.attrs {
        if old_el.attr(nk) != Some(nv.as_str()) {
            ops.push(DomEditOp::SetAttribute {
                path: path.clone(),
                name: nk.clone(),
                value: nv.clone(),
            });
        }
    }

    let old_txt = direct_text_only(old_el);
    let new_txt = direct_text_only(new_el);
    if old_txt != new_txt {
        ops.push(DomEditOp::ReplaceText {
            path: path.clone(),
            text: new_txt,
        });
    }

    let old_children: Vec<&XmlElement> = old_el.child_elements().collect();
    let new_children: Vec<&XmlElement> = new_el.child_elements().collect();
    let common = old_children.len().min(new_children.len());

    for idx in 0..common {
        if old_children[idx].qname == new_children[idx].qname {
            path.push(idx);
            diff_recursive(old_children[idx], new_children[idx], path, ops);
            path.pop();
        } else {
            ops.push(DomEditOp::RemoveChild {
                parent_path: path.clone(),
                index: idx,
            });
            ops.push(DomEditOp::InsertChild {
                parent_path: path.clone(),
                index: idx,
                element: new_children[idx].clone(),
            });
        }
    }

    if old_children.len() > common {
        for idx in (common..old_children.len()).rev() {
            ops.push(DomEditOp::RemoveChild {
                parent_path: path.clone(),
                index: idx,
            });
        }
    } else if new_children.len() > common {
        for (idx, item) in new_children.iter().enumerate().skip(common) {
            ops.push(DomEditOp::InsertChild {
                parent_path: path.clone(),
                index: idx,
                element: (*item).clone(),
            });
        }
    }
}

fn direct_text_only(el: &XmlElement) -> String {
    let mut s = String::new();
    for ch in &el.children {
        if let XmlNode::Text(t) = ch {
            s.push_str(t);
        }
    }
    s
}

pub fn normalize_whitespace_in_tree(el: &mut XmlElement, inherited_preserve: bool) {
    let preserve = match el.attr("xml:space") {
        Some("preserve") => true,
        Some("default") => false,
        _ => inherited_preserve,
    };
    if !preserve {
        el.children.retain(|n| match n {
            XmlNode::Text(t) => !t.trim().is_empty(),
            XmlNode::Element(_) => true,
        });
    }
    for ch in &mut el.children {
        if let XmlNode::Element(ce) = ch {
            normalize_whitespace_in_tree(ce, preserve);
        }
    }
}
