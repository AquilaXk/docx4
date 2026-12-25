// SPDX-License-Identifier: MIT OR Apache-2.0
//! Runnable example: edit body, styles, settings, numbering, header/footer,
//! footnote, comment, and typed hyperlink/SDT nodes, then perform a strict OPC save.

use docx4::{
    Block, Docx, HeaderFooterSlot, HeaderFooterStory, HyperlinkInline, InlineNode, InlineSdt,
    Paragraph, Run, RunItem, RunProps,
};
use docx4_model::{CommentEntry, NoteEntry};
use docx4_units::{BlockSummaryMask, HalfPt, Twip};

fn paragraph(text: &str) -> Paragraph {
    let mut p = Paragraph {
        inlines: vec![InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![RunItem::Text(text.to_string())],
        })],
        ..Paragraph::default()
    };
    p.recompute_summary_mask();
    p
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut doc = Docx::builder()
        .heading1("Quarterly Architecture Review")
        .paragraph("Initial draft body paragraph.")
        .header("Draft Header")
        .footer("Draft Footer")
        .build()?;

    // 1. Mutate styles and settings
    doc.styles.doc_default_r.size_hps = Some(HalfPt(22));
    doc.settings.even_and_odd_headers = true;
    doc.settings.default_tab_stop = Twip(720);

    // 2. Mutate header & add a dedicated first-page footer
    for hdr in doc.headers.values_mut() {
        hdr.blocks = vec![Block::Paragraph(paragraph("Final Approved Header"))];
    }
    doc.add_footer(
        HeaderFooterSlot::First,
        HeaderFooterStory::new_footer(vec![Block::Paragraph(paragraph("Cover Page Footer"))]),
    );

    // 3. Add a footnote and a review comment
    doc.ensure_footnotes_mut().upsert_note(NoteEntry {
        id: 1,
        note_type: None,
        extra_attrs: Vec::new(),
        blocks: vec![Block::Paragraph(paragraph("Verified against ECMA-376."))],
        summary_mask: BlockSummaryMask::new(),
    });
    doc.ensure_comments_mut().upsert_comment(CommentEntry {
        id: "1".to_string(),
        author: "Lead Reviewer".to_string(),
        date: Some("2026-12-25T12:00:00Z".to_string()),
        initials: Some("LR".to_string()),
        extra_attrs: Vec::new(),
        blocks: vec![Block::Paragraph(paragraph("Looks good to ship."))],
        summary_mask: BlockSummaryMask::new(),
    });

    // 4. Append a paragraph with typed hyperlink + inline SDT + references
    let mut rich = Paragraph::default();
    rich.inlines
        .push(InlineNode::Hyperlink(HyperlinkInline::new_anchor(
            "Appendix",
            "See Appendix",
        )));
    rich.inlines.push(InlineNode::Sdt(InlineSdt::new(
        Some("Status"),
        Some("doc_status"),
        "Approved",
    )));
    rich.inlines.push(InlineNode::CommentRangeStart {
        id: "1".to_string(),
        extra_attrs: Vec::new(),
    });
    rich.inlines.push(InlineNode::Run(Run {
        attrs: Vec::new(),
        props: RunProps::default(),
        items: vec![
            RunItem::Text(" — reviewed".to_string()),
            RunItem::FootnoteReference {
                id: 1,
                extra_attrs: Vec::new(),
            },
            RunItem::CommentReference {
                id: "1".to_string(),
                extra_attrs: Vec::new(),
            },
        ],
    }));
    rich.inlines.push(InlineNode::CommentRangeEnd {
        id: "1".to_string(),
        extra_attrs: Vec::new(),
    });
    rich.recompute_summary_mask();
    doc.document.body.blocks.push(Block::Paragraph(rich));

    // 5. Strict save + ECMA-376 validation + roundtrip verification
    let saved = doc.save_bytes()?;
    let report = Docx::validate_bytes(&saved);
    if !report.is_word_editable_clean() {
        return Err(format!("validation failed: {:?}", report.findings).into());
    }

    let reopened = Docx::open_bytes(&saved)?;
    println!("docx4 multipart_edit_and_strict_save:");
    println!("  saved_bytes:   {}", saved.len());
    println!(
        "  headers:       {}, footers: {}",
        reopened.headers.len(),
        reopened.footers.len()
    );
    println!(
        "  footnotes:     {}, comments: {}",
        reopened
            .footnotes
            .as_ref()
            .map(|n| n.notes.len())
            .unwrap_or(0),
        reopened
            .comments
            .as_ref()
            .map(|c| c.comments.len())
            .unwrap_or(0)
    );
    println!("  validation:    {:?}", report.worst_tier);
    Ok(())
}
