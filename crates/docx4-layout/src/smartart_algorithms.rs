// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::{AabbTwip, PointTwip, Twip};
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartArtLayoutFamily {
    LinearProcess,
    ChevronAccentProcess,
    ContinuousBlockProcess,
    VerticalBulletList,
    GridMatrix,
    BasicCycle,
    RadialCluster,
    OrgHierarchy,
    BasicPyramid,
    InvertedPyramid,
    StackedVenn,
    Funnel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartArtNodeInput {
    pub id: u32,
    pub parent_id: Option<u32>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedSmartArtNode {
    pub id: u32,
    pub box_twip: AabbTwip,
    pub label: String,
    pub depth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartArtConnectorSegment {
    pub from_id: u32,
    pub to_id: u32,
    pub start: PointTwip,
    pub end: PointTwip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SolvedSmartArtDiagram {
    pub family: SmartArtLayoutFamily,
    pub nodes: Vec<PlacedSmartArtNode>,
    pub connectors: Vec<SmartArtConnectorSegment>,
}

pub fn solve_smartart_diagram(
    family: SmartArtLayoutFamily,
    canvas: AabbTwip,
    inputs: &[SmartArtNodeInput],
) -> SolvedSmartArtDiagram {
    if inputs.is_empty() {
        return SolvedSmartArtDiagram {
            family,
            nodes: Vec::new(),
            connectors: Vec::new(),
        };
    }
    let w = (canvas.max_x.0 - canvas.min_x.0).max(720);
    let h = (canvas.max_y.0 - canvas.min_y.0).max(720);
    let n = inputs.len();

    let mut nodes = Vec::with_capacity(n);
    let mut connectors = Vec::new();

    match family {
        SmartArtLayoutFamily::LinearProcess
        | SmartArtLayoutFamily::ChevronAccentProcess
        | SmartArtLayoutFamily::ContinuousBlockProcess => {
            let gap = (w / ((n as i32) * 8).max(8)).clamp(60, 360);
            let box_w = ((w - gap * ((n as i32) - 1)) / (n as i32)).max(160);
            let box_h = ((h * 3) / 5).max(240);
            let y0 = canvas.min_y.0 + (h - box_h) / 2;
            for (i, inp) in inputs.iter().enumerate() {
                let x0 = canvas.min_x.0 + (i as i32) * (box_w + gap);
                let b = AabbTwip {
                    min_x: Twip(x0),
                    min_y: Twip(y0),
                    max_x: Twip(x0 + box_w),
                    max_y: Twip(y0 + box_h),
                };
                if i > 0 {
                    let prev: &PlacedSmartArtNode = &nodes[i - 1];
                    connectors.push(SmartArtConnectorSegment {
                        from_id: prev.id,
                        to_id: inp.id,
                        start: PointTwip::new(prev.box_twip.max_x.0, y0 + box_h / 2),
                        end: PointTwip::new(b.min_x.0, y0 + box_h / 2),
                    });
                }
                nodes.push(PlacedSmartArtNode {
                    id: inp.id,
                    box_twip: b,
                    label: inp.label.clone(),
                    depth: 0,
                });
            }
        }
        SmartArtLayoutFamily::VerticalBulletList | SmartArtLayoutFamily::Funnel => {
            let gap = (h / ((n as i32) * 8).max(8)).clamp(40, 240);
            let row_h = ((h - gap * ((n as i32) - 1)) / (n as i32)).max(160);
            for (i, inp) in inputs.iter().enumerate() {
                let shrink = if family == SmartArtLayoutFamily::Funnel {
                    ((w as f64) * 0.35 * ((i as f64) / (n.max(1) as f64))).round() as i32
                } else {
                    0
                };
                let y0 = canvas.min_y.0 + (i as i32) * (row_h + gap);
                nodes.push(PlacedSmartArtNode {
                    id: inp.id,
                    box_twip: AabbTwip {
                        min_x: Twip(canvas.min_x.0 + shrink),
                        min_y: Twip(y0),
                        max_x: Twip(canvas.max_x.0 - shrink),
                        max_y: Twip(y0 + row_h),
                    },
                    label: inp.label.clone(),
                    depth: 0,
                });
            }
        }
        SmartArtLayoutFamily::GridMatrix => {
            let cols = ((n as f64).sqrt().ceil() as usize).max(1);
            let rows = n.div_ceil(cols);
            let gap = 120i32;
            let cw = ((w - gap * ((cols as i32) - 1)) / (cols as i32)).max(160);
            let rh = ((h - gap * ((rows as i32) - 1)) / (rows as i32)).max(160);
            for (i, inp) in inputs.iter().enumerate() {
                let c = (i % cols) as i32;
                let r = (i / cols) as i32;
                let x0 = canvas.min_x.0 + c * (cw + gap);
                let y0 = canvas.min_y.0 + r * (rh + gap);
                nodes.push(PlacedSmartArtNode {
                    id: inp.id,
                    box_twip: AabbTwip {
                        min_x: Twip(x0),
                        min_y: Twip(y0),
                        max_x: Twip(x0 + cw),
                        max_y: Twip(y0 + rh),
                    },
                    label: inp.label.clone(),
                    depth: 0,
                });
            }
        }
        SmartArtLayoutFamily::BasicCycle | SmartArtLayoutFamily::StackedVenn => {
            let cx = canvas.min_x.0 as f64 + (w as f64) * 0.5;
            let cy = canvas.min_y.0 as f64 + (h as f64) * 0.5;
            let rad_x = (w as f64) * 0.34;
            let rad_y = (h as f64) * 0.34;
            let nw = ((w as f64) * 0.24).round().max(240.0) as i32;
            let nh = ((h as f64) * 0.20).round().max(200.0) as i32;
            for (i, inp) in inputs.iter().enumerate() {
                let ang = (2.0 * PI * (i as f64)) / (n as f64) - PI * 0.5;
                let px = (cx + rad_x * ang.cos()).round() as i32;
                let py = (cy + rad_y * ang.sin()).round() as i32;
                nodes.push(PlacedSmartArtNode {
                    id: inp.id,
                    box_twip: AabbTwip {
                        min_x: Twip(px - nw / 2),
                        min_y: Twip(py - nh / 2),
                        max_x: Twip(px + nw / 2),
                        max_y: Twip(py + nh / 2),
                    },
                    label: inp.label.clone(),
                    depth: 0,
                });
            }
            for i in 0..nodes.len() {
                let j = (i + 1) % nodes.len();
                if nodes.len() > 1 {
                    let a = &nodes[i];
                    let b = &nodes[j];
                    connectors.push(SmartArtConnectorSegment {
                        from_id: a.id,
                        to_id: b.id,
                        start: PointTwip::new(
                            (a.box_twip.min_x.0 + a.box_twip.max_x.0) / 2,
                            (a.box_twip.min_y.0 + a.box_twip.max_y.0) / 2,
                        ),
                        end: PointTwip::new(
                            (b.box_twip.min_x.0 + b.box_twip.max_x.0) / 2,
                            (b.box_twip.min_y.0 + b.box_twip.max_y.0) / 2,
                        ),
                    });
                }
            }
        }
        SmartArtLayoutFamily::RadialCluster => {
            let cx = canvas.min_x.0 + w / 2;
            let cy = canvas.min_y.0 + h / 2;
            let nw = (w / 5).max(240);
            let nh = (h / 5).max(200);
            nodes.push(PlacedSmartArtNode {
                id: inputs[0].id,
                box_twip: AabbTwip {
                    min_x: Twip(cx - nw / 2),
                    min_y: Twip(cy - nh / 2),
                    max_x: Twip(cx + nw / 2),
                    max_y: Twip(cy + nh / 2),
                },
                label: inputs[0].label.clone(),
                depth: 0,
            });
            let satellites = &inputs[1..];
            for (i, sat) in satellites.iter().enumerate() {
                let ang = (2.0 * PI * (i as f64)) / (satellites.len().max(1) as f64) - PI * 0.5;
                let px = cx + ((w as f64) * 0.36 * ang.cos()).round() as i32;
                let py = cy + ((h as f64) * 0.36 * ang.sin()).round() as i32;
                nodes.push(PlacedSmartArtNode {
                    id: sat.id,
                    box_twip: AabbTwip {
                        min_x: Twip(px - nw / 2),
                        min_y: Twip(py - nh / 2),
                        max_x: Twip(px + nw / 2),
                        max_y: Twip(py + nh / 2),
                    },
                    label: sat.label.clone(),
                    depth: 1,
                });
                connectors.push(SmartArtConnectorSegment {
                    from_id: inputs[0].id,
                    to_id: sat.id,
                    start: PointTwip::new(cx, cy),
                    end: PointTwip::new(px, py),
                });
            }
        }
        SmartArtLayoutFamily::OrgHierarchy => {
            let mut levels: Vec<Vec<&SmartArtNodeInput>> = Vec::new();
            for inp in inputs {
                let depth = compute_org_depth(inp, inputs);
                while levels.len() <= depth {
                    levels.push(Vec::new());
                }
                levels[depth].push(inp);
            }
            let num_lvls = levels.len().max(1) as i32;
            let v_gap = 160i32;
            let row_h = ((h - v_gap * (num_lvls - 1)) / num_lvls).clamp(180, 900);
            for (d, row) in levels.iter().enumerate() {
                let cnt = row.len().max(1) as i32;
                let h_gap = 120i32;
                let bw = ((w - h_gap * (cnt - 1)) / cnt).clamp(180, 2400);
                let total_rw = cnt * bw + (cnt - 1) * h_gap;
                let start_x = canvas.min_x.0 + (w - total_rw) / 2;
                let y0 = canvas.min_y.0 + (d as i32) * (row_h + v_gap);
                for (ci, inp) in row.iter().enumerate() {
                    let x0 = start_x + (ci as i32) * (bw + h_gap);
                    nodes.push(PlacedSmartArtNode {
                        id: inp.id,
                        box_twip: AabbTwip {
                            min_x: Twip(x0),
                            min_y: Twip(y0),
                            max_x: Twip(x0 + bw),
                            max_y: Twip(y0 + row_h),
                        },
                        label: inp.label.clone(),
                        depth: d,
                    });
                }
            }
            for inp in inputs {
                if let Some(pid) = inp.parent_id {
                    if let (Some(pnode), Some(cnode)) = (
                        nodes.iter().find(|x| x.id == pid),
                        nodes.iter().find(|x| x.id == inp.id),
                    ) {
                        connectors.push(SmartArtConnectorSegment {
                            from_id: pid,
                            to_id: inp.id,
                            start: PointTwip::new(
                                (pnode.box_twip.min_x.0 + pnode.box_twip.max_x.0) / 2,
                                pnode.box_twip.max_y.0,
                            ),
                            end: PointTwip::new(
                                (cnode.box_twip.min_x.0 + cnode.box_twip.max_x.0) / 2,
                                cnode.box_twip.min_y.0,
                            ),
                        });
                    }
                }
            }
        }
        SmartArtLayoutFamily::BasicPyramid | SmartArtLayoutFamily::InvertedPyramid => {
            let gap = 60i32;
            let band_h = ((h - gap * ((n as i32) - 1)) / (n as i32)).max(160);
            for (i, inp) in inputs.iter().enumerate() {
                let frac = if family == SmartArtLayoutFamily::BasicPyramid {
                    ((i + 1) as f64) / (n as f64)
                } else {
                    ((n - i) as f64) / (n as f64)
                };
                let band_w = ((w as f64) * (0.25 + 0.75 * frac)).round() as i32;
                let x0 = canvas.min_x.0 + (w - band_w) / 2;
                let y0 = canvas.min_y.0 + (i as i32) * (band_h + gap);
                nodes.push(PlacedSmartArtNode {
                    id: inp.id,
                    box_twip: AabbTwip {
                        min_x: Twip(x0),
                        min_y: Twip(y0),
                        max_x: Twip(x0 + band_w),
                        max_y: Twip(y0 + band_h),
                    },
                    label: inp.label.clone(),
                    depth: i,
                });
            }
        }
    }

    SolvedSmartArtDiagram {
        family,
        nodes,
        connectors,
    }
}

fn compute_org_depth(node: &SmartArtNodeInput, all: &[SmartArtNodeInput]) -> usize {
    let mut d = 0usize;
    let mut cur = node.parent_id;
    while let Some(pid) = cur {
        if d >= 16 {
            break;
        }
        d += 1;
        cur = all.iter().find(|n| n.id == pid).and_then(|n| n.parent_id);
    }
    d
}
