//! Algorithmic SmartArt diagram layout solvers producing full `DrawingScene` vector graphics.
//!
//! Supports Chevron Process, Basic Block List, Hierarchy/Org-Chart (Reingold-Tilford tidy tree),
//! Cycle (radial nodes + curved arcs), Matrix (2x2 / NxN), Pyramid, Funnel, Timeline, and Venn.

use std::collections::HashMap;

use docx4_units::{AabbTwip, BlockSummaryMask, DashPatternBits, PointTwip, Twip};
use docx4_xml::{XmlElement, XmlNode};

use crate::connector_routing::{
    apply_line_ends_and_trim, tessellate_connector_topology, ConnectorTopology,
};
use crate::{
    extract_smartart_plain_tokens, ArrowEndSize, ArrowEndSpec, ArrowHeadKind, DrawingScene,
    FlattenedShape, TessellatedContour, TextboxPayload, TextboxVAnchor,
};

/// Default Office theme palette used by SmartArt layout synthesis.
pub const SMARTART_PALETTE: [&str; 6] =
    ["2F5597", "2E75B6", "548235", "C55A11", "BF9000", "70AD47"];

/// Supported algorithmic SmartArt diagram layout families.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartArtLayoutKind {
    ChevronProcess,
    BasicBlockList,
    HierarchyOrgChart,
    Cycle,
    Matrix,
    Pyramid,
    Funnel,
    Timeline,
    Venn,
}

/// Tree node extracted from `<dgm:ptLst>` and `<dgm:cxnLst>` (`parOf` edges).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartArtNode {
    pub id: String,
    pub label: String,
    pub children: Vec<SmartArtNode>,
}

impl SmartArtNode {
    /// Creates a leaf node with the given identifier and text label.
    pub fn leaf(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            children: Vec::new(),
        }
    }
}

/// Complete diagram input model fed into SmartArt layout algorithms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartArtDiagramModel {
    pub layout: SmartArtLayoutKind,
    pub roots: Vec<SmartArtNode>,
}

/// Detects the most appropriate `SmartArtLayoutKind` from `<dgm:dataModel>` metadata or hierarchy.
pub fn detect_smartart_layout_kind(
    root: &XmlElement,
    tree_roots: &[SmartArtNode],
) -> SmartArtLayoutKind {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        for (_, v) in &el.attrs {
            if let Some(kind) = classify_layout_token(v) {
                return kind;
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
    let has_hierarchy = tree_roots.len() == 1 && !tree_roots[0].children.is_empty();
    if has_hierarchy {
        SmartArtLayoutKind::HierarchyOrgChart
    } else {
        SmartArtLayoutKind::ChevronProcess
    }
}

fn classify_layout_token(val: &str) -> Option<SmartArtLayoutKind> {
    let low = val.to_ascii_lowercase();
    if low.contains("hierarchy") || low.contains("orgchart") {
        Some(SmartArtLayoutKind::HierarchyOrgChart)
    } else if low.contains("cycle") || low.contains("radial") {
        Some(SmartArtLayoutKind::Cycle)
    } else if low.contains("matrix") {
        Some(SmartArtLayoutKind::Matrix)
    } else if low.contains("pyramid") {
        Some(SmartArtLayoutKind::Pyramid)
    } else if low.contains("funnel") {
        Some(SmartArtLayoutKind::Funnel)
    } else if low.contains("timeline") {
        Some(SmartArtLayoutKind::Timeline)
    } else if low.contains("venn") {
        Some(SmartArtLayoutKind::Venn)
    } else if low.contains("blocklist") || low.contains("list") {
        Some(SmartArtLayoutKind::BasicBlockList)
    } else if low.contains("chevron") || low.contains("process") {
        Some(SmartArtLayoutKind::ChevronProcess)
    } else {
        None
    }
}

/// Builds a hierarchical forest of `SmartArtNode`s from `<dgm:ptLst>` and `<dgm:cxnLst>`.
pub fn parse_smartart_tree_from_data_model(root: &XmlElement) -> Vec<SmartArtNode> {
    let mut order: Vec<String> = Vec::new();
    let mut labels: HashMap<String, String> = HashMap::new();
    if let Some(pt_lst) = root.child_elements().find(|c| c.local_name() == "ptLst") {
        for pt in pt_lst.child_elements() {
            if pt.local_name() != "pt" {
                continue;
            }
            let pt_type = pt.attr("type").unwrap_or("node");
            if matches!(pt_type, "doc" | "parTrans" | "sibTrans" | "pres") {
                continue;
            }
            let id = pt.attr("modelId").unwrap_or("").to_string();
            let txt = pt
                .child_elements()
                .find(|c| c.local_name() == "t")
                .map(extract_smartart_plain_tokens)
                .unwrap_or_default()
                .trim()
                .to_string();
            if !txt.is_empty() {
                let key = if id.is_empty() {
                    format!("node_{}", order.len())
                } else {
                    id
                };
                order.push(key.clone());
                labels.insert(key, txt);
            }
        }
    }
    let (children_map, has_parent) = collect_par_of_edges(root, &labels);
    let mut visited = std::collections::HashSet::new();
    let mut roots = Vec::new();
    for id in &order {
        if !has_parent.contains(id) {
            if let Some(node) = build_tree_recursive(id, &labels, &children_map, &mut visited, 0) {
                roots.push(node);
            }
        }
    }
    roots
}

fn collect_par_of_edges(
    root: &XmlElement,
    labels: &HashMap<String, String>,
) -> (
    HashMap<String, Vec<String>>,
    std::collections::HashSet<String>,
) {
    let mut children_map: HashMap<String, Vec<String>> = HashMap::new();
    let mut has_parent = std::collections::HashSet::new();
    let Some(cxn_lst) = root.child_elements().find(|c| c.local_name() == "cxnLst") else {
        return (children_map, has_parent);
    };
    let mut edges: Vec<(u32, String, String)> = Vec::new();
    for cxn in cxn_lst.child_elements() {
        if cxn.local_name() != "cxn" {
            continue;
        }
        let ctype = cxn.attr("type").unwrap_or("parOf");
        if ctype != "parOf" {
            continue;
        }
        let (Some(src), Some(dst)) = (cxn.attr("srcId"), cxn.attr("destId")) else {
            continue;
        };
        if labels.contains_key(src) && labels.contains_key(dst) && src != dst {
            let ord = cxn
                .attr("srcOrd")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0);
            edges.push((ord, src.to_string(), dst.to_string()));
        }
    }
    edges.sort_by_key(|&(ord, _, _)| ord);
    for (_, src, dst) in edges {
        has_parent.insert(dst.clone());
        children_map.entry(src).or_default().push(dst);
    }
    (children_map, has_parent)
}

fn build_tree_recursive(
    id: &str,
    labels: &HashMap<String, String>,
    children_map: &HashMap<String, Vec<String>>,
    visited: &mut std::collections::HashSet<String>,
    depth: u8,
) -> Option<SmartArtNode> {
    if depth > 16 || !visited.insert(id.to_string()) {
        return None;
    }
    let label = labels.get(id)?.clone();
    let mut children = Vec::new();
    if let Some(cids) = children_map.get(id) {
        for cid in cids {
            if let Some(child) = build_tree_recursive(cid, labels, children_map, visited, depth + 1)
            {
                children.push(child);
            }
        }
    }
    Some(SmartArtNode {
        id: id.to_string(),
        label,
        children,
    })
}

/// Compiles a `SmartArtDiagramModel` into a complete `DrawingScene` inside `(extent_w, extent_h)`.
pub fn compile_smartart_diagram(
    model: &SmartArtDiagramModel,
    extent_w: Twip,
    extent_h: Twip,
) -> Option<DrawingScene> {
    if model.roots.is_empty() {
        return None;
    }
    let w = extent_w.0.max(1800);
    let h = extent_h.0.max(900);
    let flat_labels = flatten_node_labels(&model.roots);
    let mut shapes = match model.layout {
        SmartArtLayoutKind::ChevronProcess => layout_chevron_process(&flat_labels, w, h),
        SmartArtLayoutKind::BasicBlockList => layout_basic_block_list(&flat_labels, w, h),
        SmartArtLayoutKind::HierarchyOrgChart => layout_hierarchy_org_chart(&model.roots, w, h),
        SmartArtLayoutKind::Cycle => layout_cycle(&flat_labels, w, h),
        SmartArtLayoutKind::Matrix => layout_matrix(&flat_labels, w, h),
        SmartArtLayoutKind::Pyramid => layout_pyramid(&flat_labels, w, h),
        SmartArtLayoutKind::Funnel => layout_funnel(&flat_labels, w, h),
        SmartArtLayoutKind::Timeline => layout_timeline(&flat_labels, w, h),
        SmartArtLayoutKind::Venn => layout_venn(&flat_labels, w, h),
    };
    if shapes.is_empty() {
        return None;
    }
    let domain = AabbTwip::from_xywh(Twip::ZERO, Twip::ZERO, Twip(w), Twip(h)).inflate(Twip(40));
    for sh in &mut shapes {
        sh.grid_mask64 = sh.bounds.inflate(Twip(90)).occupancy_mask_8x8(domain);
    }
    let flags = BlockSummaryMask::HAS_DRAWING
        | BlockSummaryMask::HAS_SMARTART
        | BlockSummaryMask::HAS_TEXTBOX
        | BlockSummaryMask::HAS_VECTOR_ARROW;
    Some(DrawingScene {
        extent_width: Twip(w),
        extent_height: Twip(h),
        domain_bounds: domain,
        summary_flags: flags,
        shapes,
    })
}

/// Lays out interlocking horizontal chevron arrows with centered white textboxes.
pub fn layout_chevron_process(labels: &[String], w: i32, h: i32) -> Vec<FlattenedShape> {
    let n = labels.len();
    if n == 0 {
        return Vec::new();
    }
    let pad_x = 60i32;
    let gap = 45i32;
    let usable_w = (w - pad_x * 2 - gap * (n.saturating_sub(1) as i32)).max(400);
    let item_w = usable_w / (n as i32);
    let notch = (item_w / 5).clamp(70, 260);
    let box_h = ((h * 66) / 100).clamp(360, h - 80);
    let y0 = (h - box_h) / 2;
    let mut out = Vec::with_capacity(n);
    for (i, lbl) in labels.iter().enumerate() {
        let x0 = pad_x + (i as i32) * (item_w + gap);
        let pts = if i == 0 {
            vec![
                PointTwip::new(x0, y0),
                PointTwip::new(x0 + item_w - notch, y0),
                PointTwip::new(x0 + item_w, y0 + box_h / 2),
                PointTwip::new(x0 + item_w - notch, y0 + box_h),
                PointTwip::new(x0, y0 + box_h),
            ]
        } else {
            vec![
                PointTwip::new(x0, y0),
                PointTwip::new(x0 + item_w - notch, y0),
                PointTwip::new(x0 + item_w, y0 + box_h / 2),
                PointTwip::new(x0 + item_w - notch, y0 + box_h),
                PointTwip::new(x0, y0 + box_h),
                PointTwip::new(x0 + notch, y0 + box_h / 2),
            ]
        };
        let col = SMARTART_PALETTE[i % SMARTART_PALETTE.len()];
        let tb = AabbTwip::from_xywh(
            Twip(x0 + notch / 2),
            Twip(y0),
            Twip((item_w - notch).max(160)),
            Twip(box_h),
        );
        out.push(make_labeled_polygon_shape(
            (i + 1) as u16,
            format!("Chevron{}", i + 1),
            pts,
            col,
            None,
            lbl,
            tb,
            "FFFFFF",
        ));
    }
    out
}

/// Lays out a balanced multi-column grid of rounded cards.
pub fn layout_basic_block_list(labels: &[String], w: i32, h: i32) -> Vec<FlattenedShape> {
    let n = labels.len();
    if n == 0 {
        return Vec::new();
    }
    let cols = ((n as f64).sqrt().ceil() as usize).clamp(1, 4);
    let rows = n.div_ceil(cols);
    let gap = 90i32;
    let cell_w = ((w - gap * (cols as i32 + 1)) / (cols as i32)).max(240);
    let cell_h = ((h - gap * (rows as i32 + 1)) / (rows as i32)).max(220);
    let mut out = Vec::with_capacity(n);
    for (i, lbl) in labels.iter().enumerate() {
        let (r, c) = (i / cols, i % cols);
        let x0 = gap + (c as i32) * (cell_w + gap);
        let y0 = gap + (r as i32) * (cell_h + gap);
        let pts = rounded_rect_at(x0, y0, cell_w, cell_h, (cell_h / 7).min(120));
        let col = SMARTART_PALETTE[i % SMARTART_PALETTE.len()];
        let tb = AabbTwip::from_xywh(Twip(x0), Twip(y0), Twip(cell_w), Twip(cell_h));
        out.push(make_labeled_polygon_shape(
            (i + 1) as u16,
            format!("Block{}", i + 1),
            pts,
            col,
            None,
            lbl,
            tb,
            "FFFFFF",
        ));
    }
    out
}

/// Reingold-Tilford tidy-tree internal node used for exact hierarchical org-chart layout.
struct TidyNode {
    label: String,
    prelim_x: f64,
    modifier: f64,
    abs_x: f64,
    depth: usize,
    children: Vec<TidyNode>,
}

/// Lays out a Hierarchy / Org-Chart using the Reingold-Tilford tidy tree algorithm with elbow connectors.
pub fn layout_hierarchy_org_chart(roots: &[SmartArtNode], w: i32, h: i32) -> Vec<FlattenedShape> {
    let mut forest: Vec<TidyNode> = roots.iter().map(|r| build_tidy_tree(r, 0)).collect();
    let mut offset_x = 0.0f64;
    for tree in &mut forest {
        tidy_first_walk(tree);
        tidy_second_walk(tree, offset_x - tree.prelim_x);
        let (_, max_x, _) = tidy_extents(tree);
        offset_x = max_x + 1.5;
    }
    let (mut min_x, mut max_x, mut max_depth) = (f64::INFINITY, f64::NEG_INFINITY, 0usize);
    for tree in &forest {
        let (lo, hi, md) = tidy_extents(tree);
        min_x = min_x.min(lo);
        max_x = max_x.max(hi);
        max_depth = max_depth.max(md);
    }
    if !min_x.is_finite() {
        return Vec::new();
    }
    let span_x = (max_x - min_x).max(1.0);
    let levels = (max_depth + 1).max(1);
    let box_w = (((w as f64) * 0.78) / (span_x + 1.0))
        .clamp(320.0, 1800.0)
        .round() as i32;
    let box_h = (((h as f64) * 0.62) / (levels as f64))
        .clamp(240.0, 720.0)
        .round() as i32;
    let mut out = Vec::new();
    let mut next_id = 1u16;
    for tree in &forest {
        emit_tidy_tree_shapes(
            tree,
            min_x,
            span_x,
            levels,
            w,
            h,
            box_w,
            box_h,
            &mut next_id,
            &mut out,
        );
    }
    out
}

fn build_tidy_tree(node: &SmartArtNode, depth: usize) -> TidyNode {
    TidyNode {
        label: node.label.clone(),
        prelim_x: 0.0,
        modifier: 0.0,
        abs_x: 0.0,
        depth,
        children: node
            .children
            .iter()
            .map(|c| build_tidy_tree(c, depth + 1))
            .collect(),
    }
}

fn tidy_first_walk(node: &mut TidyNode) {
    if node.children.is_empty() {
        node.prelim_x = 0.0;
        return;
    }
    for child in &mut node.children {
        tidy_first_walk(child);
    }
    let mut prev_right = right_contour(&node.children[0], 0.0);
    for i in 1..node.children.len() {
        let cur_left = left_contour(&node.children[i], 0.0);
        let shift = compute_contour_separation(&prev_right, &cur_left, 1.2);
        node.children[i].prelim_x += shift;
        node.children[i].modifier += shift;
        let cur_right = right_contour(&node.children[i], 0.0);
        merge_right_contour(&mut prev_right, &cur_right);
    }
    let first_x = node.children[0].prelim_x;
    let last_x = node.children[node.children.len() - 1].prelim_x;
    node.prelim_x = (first_x + last_x) * 0.5;
}

fn tidy_second_walk(node: &mut TidyNode, mod_sum: f64) {
    node.abs_x = node.prelim_x + mod_sum;
    let next_mod = mod_sum + node.modifier;
    for child in &mut node.children {
        tidy_second_walk(child, next_mod);
    }
}

fn left_contour(node: &TidyNode, mod_sum: f64) -> Vec<f64> {
    let mut res = vec![node.prelim_x + mod_sum];
    let child_mod = mod_sum + node.modifier;
    for child in &node.children {
        let sub = left_contour(child, child_mod);
        for (d, &x) in sub.iter().enumerate() {
            if d + 1 >= res.len() {
                res.push(x);
            } else {
                res[d + 1] = res[d + 1].min(x);
            }
        }
    }
    res
}

fn right_contour(node: &TidyNode, mod_sum: f64) -> Vec<f64> {
    let mut res = vec![node.prelim_x + mod_sum];
    let child_mod = mod_sum + node.modifier;
    for child in &node.children {
        let sub = right_contour(child, child_mod);
        for (d, &x) in sub.iter().enumerate() {
            if d + 1 >= res.len() {
                res.push(x);
            } else {
                res[d + 1] = res[d + 1].max(x);
            }
        }
    }
    res
}

fn compute_contour_separation(prev_right: &[f64], cur_left: &[f64], min_sep: f64) -> f64 {
    let mut shift = 0.0f64;
    for (&r, &l) in prev_right.iter().zip(cur_left.iter()) {
        let needed = (r + min_sep) - l;
        if needed > shift {
            shift = needed;
        }
    }
    shift
}

fn merge_right_contour(acc: &mut Vec<f64>, next: &[f64]) {
    for (d, &x) in next.iter().enumerate() {
        if d >= acc.len() {
            acc.push(x);
        } else {
            acc[d] = acc[d].max(x);
        }
    }
}

fn tidy_extents(node: &TidyNode) -> (f64, f64, usize) {
    let (mut lo, mut hi, mut md) = (node.abs_x, node.abs_x, node.depth);
    for c in &node.children {
        let (clo, chi, cmd) = tidy_extents(c);
        lo = lo.min(clo);
        hi = hi.max(chi);
        md = md.max(cmd);
    }
    (lo, hi, md)
}

#[allow(clippy::too_many_arguments)]
fn emit_tidy_tree_shapes(
    node: &TidyNode,
    min_x: f64,
    span_x: f64,
    levels: usize,
    w: i32,
    h: i32,
    box_w: i32,
    box_h: i32,
    next_id: &mut u16,
    out: &mut Vec<FlattenedShape>,
) {
    let (cx, cy) = map_tidy_coords(
        node.abs_x, node.depth, min_x, span_x, levels, w, h, box_w, box_h,
    );
    for child in &node.children {
        let (ccx, ccy) = map_tidy_coords(
            child.abs_x,
            child.depth,
            min_x,
            span_x,
            levels,
            w,
            h,
            box_w,
            box_h,
        );
        let mid_y = (cy + box_h / 2 + ccy - box_h / 2) / 2;
        let conn = vec![
            PointTwip::new(cx, cy + box_h / 2),
            PointTwip::new(cx, mid_y),
            PointTwip::new(ccx, mid_y),
            PointTwip::new(ccx, ccy - box_h / 2),
        ];
        out.push(make_connector_shape(*next_id, conn, "64748B", false));
        *next_id = next_id.saturating_add(1);
        emit_tidy_tree_shapes(
            child, min_x, span_x, levels, w, h, box_w, box_h, next_id, out,
        );
    }
    let (x0, y0) = (cx - box_w / 2, cy - box_h / 2);
    let col = SMARTART_PALETTE[node.depth % SMARTART_PALETTE.len()];
    let pts = rounded_rect_at(x0, y0, box_w, box_h, 80);
    let tb = AabbTwip::from_xywh(Twip(x0), Twip(y0), Twip(box_w), Twip(box_h));
    out.push(make_labeled_polygon_shape(
        *next_id,
        format!("OrgNode{}", *next_id),
        pts,
        col,
        None,
        &node.label,
        tb,
        "FFFFFF",
    ));
    *next_id = next_id.saturating_add(1);
}

#[allow(clippy::too_many_arguments)]
fn map_tidy_coords(
    abs_x: f64,
    depth: usize,
    min_x: f64,
    span_x: f64,
    levels: usize,
    w: i32,
    h: i32,
    box_w: i32,
    box_h: i32,
) -> (i32, i32) {
    let margin_x = box_w / 2 + 80;
    let margin_y = box_h / 2 + 60;
    let usable_w = (w - margin_x * 2).max(100);
    let usable_h = (h - margin_y * 2).max(100);
    let fx = if span_x < 1e-6 {
        0.5
    } else {
        (abs_x - min_x) / span_x
    };
    let fy = if levels <= 1 {
        0.5
    } else {
        (depth as f64) / ((levels - 1) as f64)
    };
    (
        margin_x + ((usable_w as f64) * fx).round() as i32,
        margin_y + ((usable_h as f64) * fy).round() as i32,
    )
}

/// Lays out radial Cycle nodes around a circle connected by curved directional arcs.
pub fn layout_cycle(labels: &[String], w: i32, h: i32) -> Vec<FlattenedShape> {
    let n = labels.len();
    if n == 0 {
        return Vec::new();
    }
    let (cx, cy) = (w / 2, h / 2);
    let orbit_r = ((w.min(h) as f64) * 0.34).max(200.0);
    let node_r = (orbit_r * 0.38).clamp(150.0, 340.0).round() as i32;
    let mut out = Vec::with_capacity(n * 2);
    let mut next_id = 1u16;
    for i in 0..n {
        let a0 = -std::f64::consts::FRAC_PI_2 + (i as f64) * std::f64::consts::TAU / (n as f64);
        let a1 =
            -std::f64::consts::FRAC_PI_2 + ((i + 1) as f64) * std::f64::consts::TAU / (n as f64);
        if n >= 2 {
            let arc_pts = sample_cycle_arc(cx, cy, orbit_r, a0 + 0.32, a1 - 0.32);
            out.push(make_connector_shape(next_id, arc_pts, "64748B", true));
            next_id += 1;
        }
        let nx = cx + (orbit_r * a0.cos()).round() as i32;
        let ny = cy + (orbit_r * a0.sin()).round() as i32;
        let poly = circle_pts(nx, ny, node_r, 20);
        let tb = AabbTwip::from_xywh(
            Twip(nx - node_r),
            Twip(ny - node_r),
            Twip(node_r * 2),
            Twip(node_r * 2),
        );
        out.push(make_labeled_polygon_shape(
            next_id,
            format!("Cycle{}", i + 1),
            poly,
            SMARTART_PALETTE[i % SMARTART_PALETTE.len()],
            None,
            &labels[i],
            tb,
            "FFFFFF",
        ));
        next_id += 1;
    }
    out
}

fn sample_cycle_arc(cx: i32, cy: i32, r: f64, a0: f64, a1: f64) -> Vec<PointTwip> {
    let steps = 8usize;
    (0..=steps)
        .map(|k| {
            let ang = a0 + (a1 - a0) * (k as f64) / (steps as f64);
            PointTwip::new(
                cx + (r * ang.cos()).round() as i32,
                cy + (r * ang.sin()).round() as i32,
            )
        })
        .collect()
}

/// Lays out a 2x2 or NxN Matrix grid with optional centered hub badge.
pub fn layout_matrix(labels: &[String], w: i32, h: i32) -> Vec<FlattenedShape> {
    let n = labels.len();
    if n == 0 {
        return Vec::new();
    }
    let has_center = n == 5;
    let quad_labels = if has_center { &labels[1..] } else { labels };
    let cols = ((quad_labels.len() as f64).sqrt().ceil() as usize).max(2);
    let rows = quad_labels.len().div_ceil(cols);
    let gap = 75i32;
    let cell_w = ((w - gap * (cols as i32 + 1)) / (cols as i32)).max(240);
    let cell_h = ((h - gap * (rows as i32 + 1)) / (rows as i32)).max(200);
    let mut out = Vec::with_capacity(n);
    for (i, lbl) in quad_labels.iter().enumerate() {
        let (r, c) = (i / cols, i % cols);
        let (x0, y0) = (
            gap + (c as i32) * (cell_w + gap),
            gap + (r as i32) * (cell_h + gap),
        );
        let pts = rounded_rect_at(x0, y0, cell_w, cell_h, 90);
        let tb = AabbTwip::from_xywh(Twip(x0), Twip(y0), Twip(cell_w), Twip(cell_h));
        out.push(make_labeled_polygon_shape(
            (i + 1) as u16,
            format!("MatrixCell{}", i + 1),
            pts,
            SMARTART_PALETTE[i % SMARTART_PALETTE.len()],
            None,
            lbl,
            tb,
            "FFFFFF",
        ));
    }
    if has_center {
        let r = (w.min(h) / 6).max(160);
        let poly = circle_pts(w / 2, h / 2, r, 20);
        let tb = AabbTwip::from_xywh(Twip(w / 2 - r), Twip(h / 2 - r), Twip(r * 2), Twip(r * 2));
        out.push(make_labeled_polygon_shape(
            n as u16,
            "MatrixHub".to_string(),
            poly,
            "1E293B",
            Some("FFFFFF"),
            &labels[0],
            tb,
            "FFFFFF",
        ));
    }
    out
}

/// Lays out stacked Pyramid trapezoidal bands widening from top apex to bottom base.
pub fn layout_pyramid(labels: &[String], w: i32, h: i32) -> Vec<FlattenedShape> {
    layout_trapezoid_stack(labels, w, h, false)
}

/// Lays out inverted Funnel trapezoidal bands narrowing from top intake to bottom output.
pub fn layout_funnel(labels: &[String], w: i32, h: i32) -> Vec<FlattenedShape> {
    layout_trapezoid_stack(labels, w, h, true)
}

fn layout_trapezoid_stack(
    labels: &[String],
    w: i32,
    h: i32,
    inverted: bool,
) -> Vec<FlattenedShape> {
    let n = labels.len();
    if n == 0 {
        return Vec::new();
    }
    let pad_y = 60i32;
    let gap = 36i32;
    let band_h = ((h - pad_y * 2 - gap * (n.saturating_sub(1) as i32)) / (n as i32)).max(140);
    let max_half = ((w * 44) / 100) as f64;
    let cx = w / 2;
    let mut out = Vec::with_capacity(n);
    for (i, lbl) in labels.iter().enumerate() {
        let (f_top, f_bot) = if inverted {
            (
                1.0 - (i as f64) * 0.72 / (n as f64),
                1.0 - ((i + 1) as f64) * 0.72 / (n as f64),
            )
        } else {
            (
                ((i as f64) + 0.25) / ((n as f64) + 0.25),
                (((i + 1) as f64) + 0.25) / ((n as f64) + 0.25),
            )
        };
        let (ht, hb) = (
            (max_half * f_top).round() as i32,
            (max_half * f_bot).round() as i32,
        );
        let y0 = pad_y + (i as i32) * (band_h + gap);
        let y1 = y0 + band_h;
        let pts = vec![
            PointTwip::new(cx - ht, y0),
            PointTwip::new(cx + ht, y0),
            PointTwip::new(cx + hb, y1),
            PointTwip::new(cx - hb, y1),
        ];
        let inner_half = ht.min(hb).max(160);
        let tb = AabbTwip::from_xywh(
            Twip(cx - inner_half),
            Twip(y0),
            Twip(inner_half * 2),
            Twip(band_h),
        );
        let prefix = if inverted { "Funnel" } else { "Pyramid" };
        out.push(make_labeled_polygon_shape(
            (i + 1) as u16,
            format!("{}{}", prefix, i + 1),
            pts,
            SMARTART_PALETTE[i % SMARTART_PALETTE.len()],
            None,
            lbl,
            tb,
            "FFFFFF",
        ));
    }
    out
}

/// Lays out a horizontal Timeline spine with alternating milestone cards and stem pins.
pub fn layout_timeline(labels: &[String], w: i32, h: i32) -> Vec<FlattenedShape> {
    let n = labels.len();
    if n == 0 {
        return Vec::new();
    }
    let spine_y = h / 2;
    let mut out = Vec::with_capacity(n * 3 + 1);
    let mut next_id = 1u16;
    let spine = tessellate_connector_topology(ConnectorTopology::Straight, w - 160, 0, &[])
        .into_iter()
        .map(|p| PointTwip::new(p.x.0 + 80, spine_y))
        .collect();
    out.push(make_connector_shape(next_id, spine, "2F5597", true));
    next_id += 1;

    let slot_w = ((w - 240) as f64) / (n as f64);
    let card_w = (slot_w * 0.85).clamp(260.0, 1400.0).round() as i32;
    let card_h = ((h * 28) / 100).clamp(180, 420);
    for (i, lbl) in labels.iter().enumerate() {
        let cx = 120 + (((i as f64) + 0.5) * slot_w).round() as i32;
        let above = i % 2 == 0;
        let card_y = if above {
            (spine_y - card_h - 140).max(30)
        } else {
            (spine_y + 140).min(h - card_h - 30)
        };
        let pin_end = if above { card_y + card_h } else { card_y };
        out.push(make_connector_shape(
            next_id,
            vec![PointTwip::new(cx, spine_y), PointTwip::new(cx, pin_end)],
            "64748B",
            false,
        ));
        next_id += 1;
        let col = SMARTART_PALETTE[i % SMARTART_PALETTE.len()];
        let dot = circle_pts(cx, spine_y, 58, 12);
        out.push(make_plain_polygon_shape(
            next_id,
            format!("MilestoneDot{}", i + 1),
            dot,
            col,
            Some("FFFFFF"),
        ));
        next_id += 1;
        let bx = (cx - card_w / 2).clamp(20, w - card_w - 20);
        let card_pts = rounded_rect_at(bx, card_y, card_w, card_h, 70);
        let tb = AabbTwip::from_xywh(Twip(bx), Twip(card_y), Twip(card_w), Twip(card_h));
        out.push(make_labeled_polygon_shape(
            next_id,
            format!("TimelineCard{}", i + 1),
            card_pts,
            col,
            None,
            lbl,
            tb,
            "FFFFFF",
        ));
        next_id += 1;
    }
    out
}

/// Lays out overlapping Venn diagram circles with radially displaced non-overlapping label centroids.
pub fn layout_venn(labels: &[String], w: i32, h: i32) -> Vec<FlattenedShape> {
    let n = labels.len().min(6);
    if n == 0 {
        return Vec::new();
    }
    let (cx, cy) = (w / 2, h / 2);
    let circle_r = ((w.min(h) as f64) * if n <= 2 { 0.36 } else { 0.30 }).max(180.0);
    let offset_r = circle_r
        * if n == 1 {
            0.0
        } else if n == 2 {
            0.56
        } else {
            0.52
        };
    let mut out = Vec::with_capacity(n);
    for (i, lbl) in labels.iter().take(n).enumerate() {
        let ang = if n == 2 {
            if i == 0 {
                std::f64::consts::PI
            } else {
                0.0
            }
        } else {
            -std::f64::consts::FRAC_PI_2 + (i as f64) * std::f64::consts::TAU / (n as f64)
        };
        let nx = cx + (offset_r * ang.cos()).round() as i32;
        let ny = cy + (offset_r * ang.sin()).round() as i32;
        let poly = circle_pts(nx, ny, circle_r.round() as i32, 28);
        let lbl_x = nx + (circle_r * 0.24 * ang.cos()).round() as i32;
        let lbl_y = ny + (circle_r * 0.24 * ang.sin()).round() as i32;
        let tb_half = (circle_r * 0.55).round() as i32;
        let tb = AabbTwip::from_xywh(
            Twip(lbl_x - tb_half),
            Twip(lbl_y - tb_half / 2),
            Twip(tb_half * 2),
            Twip(tb_half),
        );
        let col = SMARTART_PALETTE[i % SMARTART_PALETTE.len()];
        out.push(make_labeled_polygon_shape(
            (i + 1) as u16,
            format!("Venn{}", i + 1),
            poly,
            col,
            Some("FFFFFF"),
            lbl,
            tb,
            "FFFFFF",
        ));
    }
    out
}

fn flatten_node_labels(roots: &[SmartArtNode]) -> Vec<String> {
    let mut out = Vec::new();
    for r in roots {
        collect_labels_preorder(r, &mut out);
    }
    out
}

fn collect_labels_preorder(node: &SmartArtNode, out: &mut Vec<String>) {
    out.push(node.label.clone());
    for c in &node.children {
        collect_labels_preorder(c, out);
    }
}

fn make_connector_shape(
    id: u16,
    mut pts: Vec<PointTwip>,
    col: &str,
    with_arrow: bool,
) -> FlattenedShape {
    let mut bounds = AabbTwip::from_points(&pts);
    let mut filled_heads = Vec::new();
    let mut open_heads = Vec::new();
    if with_arrow {
        let tail = ArrowEndSpec {
            kind: ArrowHeadKind::Stealth,
            width_size: ArrowEndSize::Medium,
            len_size: ArrowEndSize::Medium,
        };
        apply_line_ends_and_trim(
            &mut pts,
            Twip(22),
            col,
            ArrowEndSpec::default(),
            tail,
            &mut filled_heads,
            &mut open_heads,
            &mut bounds,
        );
    }
    FlattenedShape {
        shape_id: id,
        doc_pr_name: format!("SmartArtConn{}", id),
        group_depth: 0,
        bounds,
        grid_mask64: 0,
        contours: vec![TessellatedContour {
            points: pts,
            closed: false,
            fill_hex: None,
            stroke: Some((col.to_string(), Twip(22), DashPatternBits::SOLID)),
        }],
        arrowhead_polygons: filled_heads,
        open_arrow_strokes: open_heads,
        textbox_rect: None,
        textbox: None,
    }
}

fn make_plain_polygon_shape(
    id: u16,
    name: String,
    pts: Vec<PointTwip>,
    fill_hex: &str,
    stroke_hex: Option<&str>,
) -> FlattenedShape {
    let bounds = AabbTwip::from_points(&pts);
    FlattenedShape {
        shape_id: id,
        doc_pr_name: name,
        group_depth: 0,
        bounds,
        grid_mask64: 0,
        contours: vec![TessellatedContour {
            points: pts,
            closed: true,
            fill_hex: Some(fill_hex.to_string()),
            stroke: stroke_hex.map(|c| (c.to_string(), Twip(18), DashPatternBits::SOLID)),
        }],
        arrowhead_polygons: Vec::new(),
        open_arrow_strokes: Vec::new(),
        textbox_rect: None,
        textbox: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn make_labeled_polygon_shape(
    id: u16,
    name: String,
    pts: Vec<PointTwip>,
    fill_hex: &str,
    stroke_hex: Option<&str>,
    label: &str,
    tb_rect: AabbTwip,
    text_color: &str,
) -> FlattenedShape {
    let bounds = AabbTwip::from_points(&pts);
    let hps = ((tb_rect.height().0 / 28).clamp(14, 24)).to_string();
    let wp = synthesize_centered_paragraph(label, text_color, &hps);
    FlattenedShape {
        shape_id: id,
        doc_pr_name: name,
        group_depth: 0,
        bounds,
        grid_mask64: 0,
        contours: vec![TessellatedContour {
            points: pts,
            closed: true,
            fill_hex: Some(fill_hex.to_string()),
            stroke: stroke_hex.map(|c| (c.to_string(), Twip(18), DashPatternBits::SOLID)),
        }],
        arrowhead_polygons: Vec::new(),
        open_arrow_strokes: Vec::new(),
        textbox_rect: Some(tb_rect),
        textbox: Some(TextboxPayload {
            inset_left: Twip(64),
            inset_top: Twip(36),
            inset_right: Twip(64),
            inset_bottom: Twip(36),
            v_anchor: TextboxVAnchor::Middle,
            wrap_text: true,
            paragraph_elements: vec![wp],
        }),
    }
}

fn synthesize_centered_paragraph(label: &str, color_hex: &str, hps_str: &str) -> XmlElement {
    let mut wp = XmlElement::new("w:p");
    let mut ppr = XmlElement::new("w:pPr");
    let mut jc = XmlElement::new("w:jc");
    jc.set_attr("w:val", "center");
    ppr.children.push(XmlNode::Element(jc));
    wp.children.push(XmlNode::Element(ppr));

    let mut wr = XmlElement::new("w:r");
    let mut rpr = XmlElement::new("w:rPr");
    rpr.children.push(XmlNode::Element(XmlElement::new("w:b")));
    let mut col_el = XmlElement::new("w:color");
    col_el.set_attr("w:val", color_hex);
    rpr.children.push(XmlNode::Element(col_el));
    let mut sz_el = XmlElement::new("w:sz");
    sz_el.set_attr("w:val", hps_str);
    rpr.children.push(XmlNode::Element(sz_el));
    wr.children.push(XmlNode::Element(rpr));

    let mut wt = XmlElement::new("w:t");
    wt.children.push(XmlNode::Text(label.to_string()));
    wr.children.push(XmlNode::Element(wt));
    wp.children.push(XmlNode::Element(wr));
    wp
}

fn rounded_rect_at(x0: i32, y0: i32, w: i32, h: i32, r: i32) -> Vec<PointTwip> {
    let rc = r.clamp(0, w.min(h) / 2);
    let mut pts = Vec::with_capacity(20);
    for &(cx, cy, a0, a1) in &[
        (x0 + w - rc, y0 + rc, 270.0, 360.0),
        (x0 + w - rc, y0 + h - rc, 0.0, 90.0),
        (x0 + rc, y0 + h - rc, 90.0, 180.0),
        (x0 + rc, y0 + rc, 180.0, 270.0),
    ] {
        for s in 0..=4 {
            let ang = (a0 + (a1 - a0) * (s as f64) / 4.0).to_radians();
            pts.push(PointTwip::new(
                cx + (rc as f64 * ang.cos()).round() as i32,
                cy + (rc as f64 * ang.sin()).round() as i32,
            ));
        }
    }
    pts
}

fn circle_pts(cx: i32, cy: i32, r: i32, sides: usize) -> Vec<PointTwip> {
    (0..sides.max(8))
        .map(|k| {
            let ang = (k as f64) * std::f64::consts::TAU / (sides.max(8) as f64);
            PointTwip::new(
                cx + (r as f64 * ang.cos()).round() as i32,
                cy + (r as f64 * ang.sin()).round() as i32,
            )
        })
        .collect()
}
