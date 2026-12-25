// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::command_registry::COMMAND_SPECS_688;
use docx4_model::{Block, InlineNode, Paragraph, Run, RunItem, RunProps, WordDocument};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandAuditContract {
    pub id: &'static str,
    pub mutates: bool,
    pub undoable: bool,
}

pub fn audit_command_contract(command_id: &str) -> Option<CommandAuditContract> {
    COMMAND_SPECS_688
        .iter()
        .find(|s| s.id == command_id)
        .map(|s| CommandAuditContract {
            id: s.id,
            mutates: s.mutates_document,
            undoable: s.mutates_document,
        })
}

pub fn insert_gallery_building_block(doc: &mut WordDocument, gallery_key: &str) -> bool {
    let text = match gallery_key {
        "cover.modern" => "Document Title",
        "header.confidential" => "CONFIDENTIAL",
        "footer.pageNumber" => "Page 1",
        "disclaimer.draft" => "DRAFT FOR INTERNAL REVIEW",
        _ => return false,
    };
    let mut p = Paragraph::default();
    p.inlines.push(InlineNode::Run(Run {
        attrs: Vec::new(),
        props: RunProps::default(),
        items: vec![RunItem::Text(text.to_string())],
    }));
    p.recompute_summary_mask();
    doc.body.blocks.push(Block::Paragraph(p));
    true
}
