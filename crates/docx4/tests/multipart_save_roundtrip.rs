// SPDX-License-Identifier: MIT OR Apache-2.0
//! Comprehensive multi-part edit and strict OPC roundtrip tests verifying that edits to
//! `styles`, `settings`, `numbering`, `headers`, `footers`, `footnotes`, `endnotes`, and
//! `comments` are serialized with valid `[Content_Types].xml` overrides and `.rels` links.

use docx4::prelude::*;
use docx4::{
    Block, CommentsStory, HeaderFooterSlot, HeaderFooterStory, InlineNode, NotesStory,
    NumberingSheet, Paragraph, Run, RunItem, RunProps,
};
use docx4_model::{CommentEntry, NoteEntry, ParagraphProps};
use docx4_numbering::{AbstractNum, LevelSuffix, NumFmt, NumInstance, NumLevel};
use docx4_style::{StyleDef, StyleKind};
use docx4_units::{BlockSummaryMask, HalfPt, Twip};

fn make_paragraph(text: &str) -> Paragraph {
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

#[test]
fn multipart_edit_styles_persists_and_validates_strictly() {
    let mut doc = Docx::builder()
        .heading1("Styles Roundtrip")
        .paragraph("Body paragraph")
        .build()
        .unwrap();

    // Edit doc defaults, mutate existing style, and insert a brand new style
    doc.styles.doc_default_r.size_hps = Some(HalfPt(26));
    doc.styles.doc_default_r.color_hex = Some("112233".to_string());
    if let Some(h1) = doc.styles.styles.get_mut("Heading1") {
        h1.r_pr.color_hex = Some("8B0000".to_string());
        h1.p_pr.space_before = Some(Twip(360));
    }
    doc.styles.styles.insert(
        "AuditCallout".to_string(),
        StyleDef {
            style_id: "AuditCallout".to_string(),
            kind: Some(StyleKind::Paragraph),
            based_on: Some("Normal".to_string()),
            is_default: false,
            p_pr: ParagraphProps {
                present: true,
                indent_left: Some(Twip(480)),
                space_after: Some(Twip(180)),
                ..ParagraphProps::default()
            },
            r_pr: RunProps {
                present: true,
                bold: Some(true),
                italic: Some(true),
                size_hps: Some(HalfPt(24)),
                color_hex: Some("004488".to_string()),
                ..RunProps::default()
            },
            table_conditionals: std::collections::HashMap::new(),
        },
    );

    let saved = doc.save_bytes().unwrap();
    let report = Docx::validate_bytes(&saved);
    assert!(
        report.is_word_editable_clean(),
        "styles edit validation failed: {:?}",
        report.findings
    );

    let reopened = Docx::open_bytes(&saved).unwrap();
    assert_eq!(reopened.styles.doc_default_r.size_hps, Some(HalfPt(26)));
    assert_eq!(
        reopened.styles.doc_default_r.color_hex.as_deref(),
        Some("112233")
    );
    let callout = reopened
        .styles
        .styles
        .get("AuditCallout")
        .expect("new custom style missing after roundtrip");
    assert_eq!(callout.based_on.as_deref(), Some("Normal"));
    assert_eq!(callout.p_pr.indent_left, Some(Twip(480)));
    assert_eq!(callout.r_pr.bold, Some(true));
    assert_eq!(callout.r_pr.italic, Some(true));
    assert_eq!(callout.r_pr.color_hex.as_deref(), Some("004488"));
}

#[test]
fn multipart_edit_settings_persists_all_typed_fields() {
    let mut doc = Docx::builder().paragraph("Settings test").build().unwrap();

    doc.settings.compatibility_mode = 14;
    doc.settings.default_tab_stop = Twip(900);
    doc.settings.even_and_odd_headers = true;
    doc.settings.adjust_line_height_in_table = true;
    doc.settings.auto_space_de = false;
    doc.settings.auto_space_dn = false;
    doc.settings.theme_lang_latin = Some("en-GB".to_string());
    doc.settings.theme_lang_east_asia = Some("ja-JP".to_string());
    doc.settings.theme_lang_bidi = Some("ar-SA".to_string());

    let saved = doc.save_bytes().unwrap();
    let report = Docx::validate_bytes(&saved);
    assert!(
        report.is_word_editable_clean(),
        "settings edit validation failed: {:?}",
        report.findings
    );

    let reopened = Docx::open_bytes(&saved).unwrap();
    assert_eq!(reopened.settings.compatibility_mode, 14);
    assert_eq!(reopened.settings.default_tab_stop, Twip(900));
    assert!(reopened.settings.even_and_odd_headers);
    assert!(reopened.settings.adjust_line_height_in_table);
    assert!(!reopened.settings.auto_space_de);
    assert!(!reopened.settings.auto_space_dn);
    assert_eq!(reopened.settings.theme_lang_latin.as_deref(), Some("en-GB"));
    assert_eq!(
        reopened.settings.theme_lang_east_asia.as_deref(),
        Some("ja-JP")
    );
    assert_eq!(reopened.settings.theme_lang_bidi.as_deref(), Some("ar-SA"));
}

#[test]
fn multipart_edit_numbering_persists_existing_and_newly_created() {
    let mut doc = Docx::builder()
        .numbered_item(1, 0, "First item")
        .build()
        .unwrap();

    // Mutate existing numbering sheet (which has raw_root populated by parse_xml)
    let ns = doc.ensure_numbering_mut();
    let mut levels: [Option<NumLevel>; 9] = Default::default();
    levels[0] = Some(NumLevel {
        ilvl: 0,
        start: 5,
        num_fmt: NumFmt::UpperRoman,
        lvl_text: "Section %1.".to_string(),
        lvl_restart: None,
        is_lgl: false,
        suff: LevelSuffix::Space,
        indent_left: Some(Twip(720)),
        indent_hanging: Some(Twip(360)),
        font_family: Some("Carlito".to_string()),
        color_hex: Some("1F4E79".to_string()),
    });
    ns.abstract_nums.insert(
        99,
        AbstractNum {
            abstract_num_id: 99,
            num_style_link: None,
            style_link: None,
            levels,
        },
    );
    ns.nums.insert(
        99,
        NumInstance {
            num_id: 99,
            abstract_num_id: 99,
            overrides: std::collections::BTreeMap::new(),
        },
    );

    let saved = doc.save_bytes().unwrap();
    let report = Docx::validate_bytes(&saved);
    assert!(
        report.is_word_editable_clean(),
        "numbering edit validation failed: {:?}",
        report.findings
    );

    let reopened = Docx::open_bytes(&saved).unwrap();
    let rns = reopened
        .numbering
        .as_ref()
        .expect("numbering missing after roundtrip");
    let (lvl, _) = rns
        .resolve_level(99, 0)
        .expect("new numId 99 missing after roundtrip");
    assert_eq!(lvl.start, 5);
    assert_eq!(lvl.num_fmt, NumFmt::UpperRoman);
    assert_eq!(lvl.lvl_text, "Section %1.");
    assert_eq!(lvl.color_hex.as_deref(), Some("1F4E79"));

    // Also verify adding numbering to a document that had none
    let mut plain = Docx::builder()
        .paragraph("No list initially")
        .build()
        .unwrap();
    assert!(plain.numbering.is_none());
    let fresh = plain.ensure_numbering_mut();
    *fresh = NumberingSheet::default();
    let mut lvls2: [Option<NumLevel>; 9] = Default::default();
    lvls2[0] = Some(NumLevel::default());
    fresh.abstract_nums.insert(
        1,
        AbstractNum {
            abstract_num_id: 1,
            num_style_link: None,
            style_link: None,
            levels: lvls2,
        },
    );
    fresh.nums.insert(
        1,
        NumInstance {
            num_id: 1,
            abstract_num_id: 1,
            overrides: std::collections::BTreeMap::new(),
        },
    );
    let saved_plain = plain.save_bytes().unwrap();
    assert!(Docx::validate_bytes(&saved_plain).is_word_editable_clean());
    let reopened_plain = Docx::open_bytes(&saved_plain).unwrap();
    assert!(reopened_plain
        .numbering
        .as_ref()
        .and_then(|n| n.resolve_level(1, 0))
        .is_some());
}

#[test]
fn multipart_edit_headers_and_footers_persists_modifications_and_additions() {
    let mut doc = Docx::builder()
        .header("Original Header")
        .footer("Original Footer")
        .paragraph("Body content")
        .build()
        .unwrap();

    assert_eq!(doc.headers.len(), 1);
    assert_eq!(doc.footers.len(), 1);

    // Mutate existing header and footer
    for hdr in doc.headers.values_mut() {
        hdr.blocks = vec![Block::Paragraph(make_paragraph("Updated Header Text"))];
    }
    for ftr in doc.footers.values_mut() {
        ftr.blocks = vec![Block::Paragraph(make_paragraph("Updated Footer Text"))];
    }

    // Add a brand-new First-page header and Even-page footer
    let first_hdr_rid = doc.add_header(
        HeaderFooterSlot::First,
        HeaderFooterStory::new_header(vec![Block::Paragraph(make_paragraph("Cover Page Header"))]),
    );
    let even_ftr_rid = doc.add_footer(
        HeaderFooterSlot::Even,
        HeaderFooterStory::new_footer(vec![Block::Paragraph(make_paragraph("Even Page Footer"))]),
    );

    let saved = doc.save_bytes().unwrap();
    let report = Docx::validate_bytes(&saved);
    assert!(
        report.is_word_editable_clean(),
        "header/footer edit validation failed: {:?}",
        report.findings
    );

    let reopened = Docx::open_bytes(&saved).unwrap();
    assert_eq!(reopened.headers.len(), 2);
    assert_eq!(reopened.footers.len(), 2);

    let all_hdr_text: Vec<String> = reopened
        .headers
        .values()
        .map(|h| {
            h.blocks
                .iter()
                .filter_map(|b| match b {
                    Block::Paragraph(p) => Some(p.plain_text()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect();
    assert!(all_hdr_text.iter().any(|t| t == "Updated Header Text"));
    assert!(all_hdr_text.iter().any(|t| t == "Cover Page Header"));
    assert!(reopened.headers.contains_key(&first_hdr_rid));

    let all_ftr_text: Vec<String> = reopened
        .footers
        .values()
        .map(|f| {
            f.blocks
                .iter()
                .filter_map(|b| match b {
                    Block::Paragraph(p) => Some(p.plain_text()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect();
    assert!(all_ftr_text.iter().any(|t| t == "Updated Footer Text"));
    assert!(all_ftr_text.iter().any(|t| t == "Even Page Footer"));
    assert!(reopened.footers.contains_key(&even_ftr_rid));
}

#[test]
fn multipart_edit_footnotes_endnotes_and_comments_roundtrip_and_removal() {
    let mut doc = Docx::builder()
        .paragraph("Body with notes and comments")
        .build()
        .unwrap();

    // Add footnote, endnote, and comment stories from scratch
    let fn_story = doc.ensure_footnotes_mut();
    fn_story.upsert_note(NoteEntry {
        id: 1,
        note_type: None,
        extra_attrs: Vec::new(),
        blocks: vec![Block::Paragraph(make_paragraph(
            "Edited footnote explanation.",
        ))],
        summary_mask: BlockSummaryMask::new(),
    });

    let en_story = doc.ensure_endnotes_mut();
    en_story.upsert_note(NoteEntry {
        id: 1,
        note_type: None,
        extra_attrs: Vec::new(),
        blocks: vec![Block::Paragraph(make_paragraph("Edited endnote citation."))],
        summary_mask: BlockSummaryMask::new(),
    });

    let cm_story = doc.ensure_comments_mut();
    cm_story.upsert_comment(CommentEntry {
        id: "7".to_string(),
        author: "Reviewer".to_string(),
        date: Some("2026-12-25T10:00:00Z".to_string()),
        initials: Some("RV".to_string()),
        extra_attrs: Vec::new(),
        blocks: vec![Block::Paragraph(make_paragraph("Please clarify metric."))],
        summary_mask: BlockSummaryMask::new(),
    });

    // Attach references in body so validator sees referenced notes/comments cleanly
    if let Some(Block::Paragraph(p)) = doc.document.body.blocks.first_mut() {
        p.inlines.insert(
            0,
            InlineNode::CommentRangeStart {
                id: "7".to_string(),
                extra_attrs: Vec::new(),
            },
        );
        p.inlines.push(InlineNode::CommentRangeEnd {
            id: "7".to_string(),
            extra_attrs: Vec::new(),
        });
        p.inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![
                RunItem::FootnoteReference {
                    id: 1,
                    extra_attrs: Vec::new(),
                },
                RunItem::EndnoteReference {
                    id: 1,
                    extra_attrs: Vec::new(),
                },
                RunItem::CommentReference {
                    id: "7".to_string(),
                    extra_attrs: Vec::new(),
                },
            ],
        }));
        p.recompute_summary_mask();
    }

    let saved1 = doc.save_bytes().unwrap();
    let report1 = Docx::validate_bytes(&saved1);
    assert!(
        report1.is_word_editable_clean(),
        "notes/comments edit validation failed: {:?}",
        report1.findings
    );

    let mut reopened = Docx::open_bytes(&saved1).unwrap();
    let fn_entry = reopened
        .footnotes
        .as_ref()
        .and_then(|s| s.notes.get(&1))
        .expect("footnote 1 missing");
    assert_eq!(
        match &fn_entry.blocks[0] {
            Block::Paragraph(p) => p.plain_text(),
            _ => String::new(),
        },
        "Edited footnote explanation."
    );
    let en_entry = reopened
        .endnotes
        .as_ref()
        .and_then(|s| s.notes.get(&1))
        .expect("endnote 1 missing");
    assert_eq!(
        match &en_entry.blocks[0] {
            Block::Paragraph(p) => p.plain_text(),
            _ => String::new(),
        },
        "Edited endnote citation."
    );
    let cm_entry = reopened
        .comments
        .as_ref()
        .and_then(|s| s.comments.get("7"))
        .expect("comment 7 missing");
    assert_eq!(cm_entry.author, "Reviewer");
    assert_eq!(
        match &cm_entry.blocks[0] {
            Block::Paragraph(p) => p.plain_text(),
            _ => String::new(),
        },
        "Please clarify metric."
    );

    // Mutate existing comment and verify second save persists change + idempotence
    if let Some(cm) = reopened
        .comments
        .as_mut()
        .and_then(|s| s.comments.get_mut("7"))
    {
        cm.blocks = vec![Block::Paragraph(make_paragraph("Resolved metric."))];
    }
    let saved2 = reopened.save_bytes().unwrap();
    let saved2_again = reopened.save_bytes().unwrap();
    assert_eq!(saved2, saved2_again, "second save must be byte-idempotent");

    let mut reopened2 = Docx::open_bytes(&saved2).unwrap();
    let updated_cm = reopened2
        .comments
        .as_ref()
        .and_then(|s| s.comments.get("7"))
        .unwrap();
    assert_eq!(
        match &updated_cm.blocks[0] {
            Block::Paragraph(p) => p.plain_text(),
            _ => String::new(),
        },
        "Resolved metric."
    );

    // Verify default constructors work cleanly
    assert!(NotesStory::new_footnotes().notes.is_empty());
    assert!(NotesStory::new_endnotes().notes.is_empty());
    assert!(CommentsStory::new().comments.is_empty());

    // Verify removing comments story cleans up part + rels cleanly without dangling rels
    reopened2.comments = None;
    if let Some(Block::Paragraph(p)) = reopened2.document.body.blocks.first_mut() {
        p.inlines.retain(|n| {
            !matches!(
                n,
                InlineNode::CommentRangeStart { .. } | InlineNode::CommentRangeEnd { .. }
            )
        });
        for n in &mut p.inlines {
            if let InlineNode::Run(r) = n {
                r.items
                    .retain(|it| !matches!(it, RunItem::CommentReference { .. }));
            }
        }
        p.recompute_summary_mask();
    }
    let saved3 = reopened2.save_bytes().unwrap();
    assert!(Docx::validate_bytes(&saved3).is_word_editable_clean());
    let reopened3 = Docx::open_bytes(&saved3).unwrap();
    assert!(reopened3.comments.is_none());
    assert!(reopened3.package.part_bytes("word/comments.xml").is_none());
}
