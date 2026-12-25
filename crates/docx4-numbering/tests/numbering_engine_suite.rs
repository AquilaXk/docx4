// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_numbering::{
    format_number_value, resolve_list_indent, AbstractNumBuilder, LevelSuffix, ListIndentInput,
    ListOutlineTracker, NumFmt, NumInstanceBuilder, NumLevelBuilder, NumberingBuilder,
    NumberingEvaluator, NumberingSheet, NumberingStyleResolver, ParagraphNumRef, StyleLinkError,
};
use docx4_units::Twip;
use docx4_xml::XmlLimits;

#[test]
fn english_roman_letter_and_text_numeral_formatters_cover_edge_cases() {
    assert_eq!(format_number_value(7, NumFmt::DecimalZero), "07");
    assert_eq!(format_number_value(10, NumFmt::DecimalZero), "10");
    assert_eq!(format_number_value(1999, NumFmt::UpperRoman), "MCMXCIX");
    assert_eq!(format_number_value(42, NumFmt::LowerRoman), "xlii");
    assert_eq!(format_number_value(1, NumFmt::Ordinal), "1st");
    assert_eq!(format_number_value(12, NumFmt::Ordinal), "12th");
    assert_eq!(format_number_value(23, NumFmt::Ordinal), "23rd");
    assert_eq!(
        format_number_value(123, NumFmt::CardinalText),
        "one hundred twenty-three"
    );
    assert_eq!(
        format_number_value(1005, NumFmt::CardinalText),
        "one thousand five"
    );
    assert_eq!(format_number_value(1, NumFmt::OrdinalText), "first");
    assert_eq!(format_number_value(12, NumFmt::OrdinalText), "twelfth");
    assert_eq!(format_number_value(21, NumFmt::OrdinalText), "twenty-first");
    assert_eq!(
        format_number_value(100, NumFmt::OrdinalText),
        "one hundredth"
    );
    assert_eq!(format_number_value(40, NumFmt::OrdinalText), "fortieth");
}

#[test]
fn korean_cjk_and_japanese_numeral_engines_match_ecma376() {
    assert_eq!(format_number_value(1, NumFmt::KoreanGanada), "가");
    assert_eq!(format_number_value(14, NumFmt::KoreanGanada), "하");
    assert_eq!(format_number_value(1, NumFmt::KoreanChosung), "ㄱ");
    assert_eq!(format_number_value(205, NumFmt::KoreanDigital), "이영오");
    assert_eq!(format_number_value(205, NumFmt::KoreanDigital2), "二〇五");
    assert_eq!(format_number_value(12, NumFmt::KoreanCounting), "십이");
    assert_eq!(
        format_number_value(12345, NumFmt::KoreanCounting),
        "만이천삼백사십오"
    );
    assert_eq!(format_number_value(12, NumFmt::KoreanLegal), "일십이");

    assert_eq!(format_number_value(1, NumFmt::IdeographTraditional), "甲");
    assert_eq!(format_number_value(15, NumFmt::ChineseCounting), "十五");
    assert_eq!(
        format_number_value(105, NumFmt::ChineseCounting),
        "一百〇五"
    );
    assert_eq!(
        format_number_value(1005, NumFmt::ChineseLegalSimplified),
        "壹仟零伍"
    );
    assert_eq!(
        format_number_value(10010, NumFmt::TaiwaneseCounting),
        "一萬零一十"
    );
    assert_eq!(
        format_number_value(3, NumFmt::IdeographEnclosedCircle),
        "㊂"
    );

    assert_eq!(format_number_value(1, NumFmt::Aiueo), "ア");
    assert_eq!(format_number_value(1, NumFmt::Iroha), "イ");
    assert_eq!(format_number_value(2, NumFmt::Iroha), "ロ");
    assert_eq!(
        format_number_value(1024, NumFmt::JapaneseCounting),
        "一千二十四"
    );
    assert_eq!(
        format_number_value(10025, NumFmt::JapaneseDigitalTenThousand),
        "一万〇〇二五"
    );
}

#[test]
fn hebrew_arabic_greek_russian_chicago_and_enclosed_formatters_match_spec() {
    assert_eq!(format_number_value(15, NumFmt::Hebrew1), "טו");
    assert_eq!(format_number_value(16, NumFmt::Hebrew1), "טז");
    assert_eq!(format_number_value(42, NumFmt::Hebrew1), "מב");
    assert_eq!(format_number_value(1, NumFmt::Hebrew2), "א");
    assert_eq!(format_number_value(1, NumFmt::ArabicAlpha), "أ");
    assert_eq!(format_number_value(3, NumFmt::ArabicAbjad), "ج");
    assert_eq!(format_number_value(123, NumFmt::ArabicAbjad), "قكج");
    assert_eq!(format_number_value(1, NumFmt::LowerGreek), "α");
    assert_eq!(format_number_value(25, NumFmt::UpperGreek), "ΑΑ");
    assert_eq!(format_number_value(1, NumFmt::RussianLower), "а");
    assert_eq!(format_number_value(33, NumFmt::RussianUpper), "АА");
    assert_eq!(format_number_value(1, NumFmt::Chicago), "*");
    assert_eq!(format_number_value(4, NumFmt::Chicago), "§");
    assert_eq!(format_number_value(5, NumFmt::Chicago), "**");
    assert_eq!(format_number_value(1, NumFmt::DecimalEnclosedCircle), "①");
    assert_eq!(format_number_value(21, NumFmt::DecimalEnclosedCircle), "㉑");
    assert_eq!(format_number_value(36, NumFmt::DecimalEnclosedCircle), "㊱");
    assert_eq!(format_number_value(5, NumFmt::DecimalEnclosedFullstop), "⒌");
    assert_eq!(format_number_value(5, NumFmt::DecimalEnclosedParen), "⑸");
    assert_eq!(
        NumFmt::parse(NumFmt::ChineseLegalSimplified.as_ooxml_str()),
        NumFmt::ChineseLegalSimplified
    );
    assert_eq!(
        NumFmt::parse(NumFmt::JapaneseDigitalTenThousand.as_ooxml_str()),
        NumFmt::JapaneseDigitalTenThousand
    );
}

#[test]
fn programmatic_builder_roundtrips_through_xml_with_overrides_and_presets() {
    let mut builder = NumberingBuilder::new();
    let legal_num = builder.add_legal_outline();
    let korean_num = builder.add_korean_legal_clause();
    let bullet_num = builder.add_bullet_hierarchy();
    let restarted = builder.add_restarted_instance(0, 0, 10);
    let sheet = builder.build();

    let xml_bytes = sheet.serialize_xml();
    let reparsed = NumberingSheet::parse_xml(&xml_bytes, &XmlLimits::default()).unwrap();
    let mut eval = NumberingEvaluator::new();

    assert_eq!(
        eval.next_marker(&reparsed, legal_num, 0).unwrap().text,
        "1."
    );
    assert_eq!(
        eval.next_marker(&reparsed, legal_num, 1).unwrap().text,
        "1.1."
    );
    assert_eq!(
        eval.next_marker(&reparsed, legal_num, 2).unwrap().text,
        "1.1.1."
    );
    assert_eq!(
        eval.next_marker(&reparsed, restarted, 0).unwrap().text,
        "10."
    );
    assert_eq!(
        eval.next_marker(&reparsed, restarted, 1).unwrap().text,
        "10.1."
    );

    assert_eq!(
        eval.next_marker(&reparsed, korean_num, 0).unwrap().text,
        "제1조"
    );
    assert_eq!(
        eval.next_marker(&reparsed, korean_num, 1).unwrap().text,
        "①"
    );
    assert_eq!(
        eval.next_marker(&reparsed, korean_num, 2).unwrap().text,
        "1."
    );
    assert_eq!(
        eval.next_marker(&reparsed, korean_num, 3).unwrap().text,
        "가."
    );

    assert_eq!(
        eval.next_marker(&reparsed, bullet_num, 0).unwrap().text,
        "•"
    );
    assert_eq!(
        eval.next_marker(&reparsed, bullet_num, 1).unwrap().text,
        "◦"
    );
    assert_eq!(
        eval.next_marker(&reparsed, bullet_num, 2).unwrap().text,
        "▪"
    );
}

#[test]
fn style_link_chain_resolution_and_cycle_detection_work_cleanly() {
    let mut builder = NumberingBuilder::new();
    let base_abs = AbstractNumBuilder::new(10)
        .style_link("ListBaseStyle")
        .level(
            NumLevelBuilder::new(0)
                .num_fmt(NumFmt::UpperRoman)
                .lvl_text("%1.")
                .build(),
        )
        .level(
            NumLevelBuilder::new(1)
                .num_fmt(NumFmt::LowerLetter)
                .lvl_text("%1.%2)")
                .build(),
        )
        .build();
    builder.add_abstract(base_abs);
    builder.add_num(NumInstanceBuilder::new(10, 10).build());

    let linked_abs = AbstractNumBuilder::new(11)
        .num_style_link("ListBaseStyle")
        .build();
    builder.add_abstract(linked_abs);
    builder.add_num(NumInstanceBuilder::new(11, 11).start_override(0, 4).build());

    let cyc_a = AbstractNumBuilder::new(20)
        .style_link("CycA")
        .num_style_link("CycB")
        .build();
    let cyc_b = AbstractNumBuilder::new(21)
        .style_link("CycB")
        .num_style_link("CycA")
        .build();
    builder.add_abstract(cyc_a);
    builder.add_abstract(cyc_b);
    builder.add_num(NumInstanceBuilder::new(20, 20).build());
    builder.add_num(NumInstanceBuilder::new(21, 21).build());

    let sheet = builder.build();
    let mut resolver = NumberingStyleResolver::new();
    resolver.register_numbering_style("ListBaseStyle", 10);
    resolver.register_numbering_style("CycA", 20);
    resolver.register_numbering_style("CycB", 21);
    resolver.register_paragraph_style(
        "ListHeading",
        None,
        ParagraphNumRef {
            num_id: Some(11),
            ilvl: Some(0),
        },
    );

    assert_eq!(
        resolver.resolve_effective_paragraph_num(Some("ListHeading"), ParagraphNumRef::default()),
        Some((11, 0))
    );
    assert_eq!(
        resolver.resolve_effective_paragraph_num(
            Some("ListHeading"),
            ParagraphNumRef {
                num_id: Some(0),
                ilvl: None,
            },
        ),
        None
    );

    let mut eval = NumberingEvaluator::new();
    let m1 = eval
        .next_marker_linked(&sheet, &resolver, 11, 0)
        .unwrap()
        .unwrap();
    let m2 = eval
        .next_marker_linked(&sheet, &resolver, 11, 1)
        .unwrap()
        .unwrap();
    assert_eq!(m1.text, "IV.");
    assert_eq!(m2.text, "IV.a)");

    let cyc_err = eval
        .next_marker_linked(&sheet, &resolver, 20, 0)
        .unwrap_err();
    assert!(matches!(cyc_err, StyleLinkError::CycleDetected(_)));
}

#[test]
fn list_indent_resolver_and_outline_tracker_compute_exact_geometry() {
    let lvl = NumLevelBuilder::new(1)
        .indent(Twip(1440), Twip(360))
        .suffix(LevelSuffix::Tab)
        .build();
    let input = ListIndentInput::from_level(&lvl);

    let narrow = resolve_list_indent(input, Twip(180), Twip(80), &[]);
    assert_eq!(narrow.marker_start_x, Twip(1080));
    assert_eq!(narrow.first_line_text_x, Twip(1440));
    assert_eq!(narrow.suffix_advance, Twip(180));

    let wide = resolve_list_indent(input, Twip(500), Twip(80), &[Twip(1800)]);
    assert_eq!(wide.first_line_text_x, Twip(1800));

    let mut space_in = input;
    space_in.suffix = LevelSuffix::Space;
    let spaced = resolve_list_indent(space_in, Twip(180), Twip(90), &[]);
    assert_eq!(spaced.first_line_text_x, Twip(1350));

    let mut tracker = ListOutlineTracker::new();
    let s1 = tracker.push_item(1, 0);
    assert_eq!(s1.sibling_index, 1);
    assert!(s1.skipped_levels.is_empty());
    let s2 = tracker.push_item(1, 2);
    assert_eq!(s2.skipped_levels, vec![1]);
    assert_eq!(s2.active_depth, 2);
    let s3 = tracker.push_item(1, 0);
    assert_eq!(s3.sibling_index, 2);
    assert_eq!(s3.active_depth, 1);
}

#[test]
fn numbering_evaluator_resets_and_snapshots_independent_num_ids() {
    let mut builder = NumberingBuilder::new();
    let num_a = builder.add_decimal_outline();
    let num_b = builder.add_legal_outline();
    let sheet = builder.build();

    let mut eval = NumberingEvaluator::new();
    assert_eq!(eval.next_marker(&sheet, num_a, 0).unwrap().text, "1.");
    assert_eq!(eval.next_marker(&sheet, num_a, 0).unwrap().text, "2.");
    assert_eq!(eval.next_marker(&sheet, num_b, 0).unwrap().text, "1.");
    assert_eq!(eval.current_counters(num_a).unwrap()[0], 2);

    eval.reset_num(num_a);
    assert!(eval.current_counters(num_a).is_none());
    assert_eq!(eval.next_marker(&sheet, num_a, 0).unwrap().text, "1.");
    assert_eq!(eval.next_marker(&sheet, num_b, 0).unwrap().text, "2.");

    eval.reset_all();
    assert!(eval.current_counters(num_b).is_none());
}

#[test]
fn numbering_template_interpolation_handles_all_nine_levels_and_is_lgl() {
    let mut ab = AbstractNumBuilder::new(1);
    for ilvl in 0..9u8 {
        let fmt = if ilvl % 2 == 0 {
            NumFmt::UpperRoman
        } else {
            NumFmt::LowerLetter
        };
        ab = ab.level(
            NumLevelBuilder::new(ilvl)
                .num_fmt(fmt)
                .lvl_text("%1-%2-%3-%4-%5-%6-%7-%8-%9")
                .is_lgl(ilvl == 8)
                .build(),
        );
    }
    let mut builder = NumberingBuilder::new();
    builder.add_abstract(ab.build());
    let num_id = builder.add_num(NumInstanceBuilder::new(1, 1).build());
    let sheet = builder.build();

    let mut eval = NumberingEvaluator::new();
    let m7 = eval.next_marker(&sheet, num_id, 7).unwrap().text;
    assert_eq!(m7, "I-a-I-a-I-a-I-a-I");
    let m8 = eval.next_marker(&sheet, num_id, 8).unwrap().text;
    assert_eq!(m8, "1-1-1-1-1-1-1-1-1");
}

#[test]
fn numbering_bullet_glyph_normalization_maps_pua_and_courier_o() {
    assert_eq!(docx4_numbering::normalize_bullet_glyph("\u{F0B7}"), "•");
    assert_eq!(docx4_numbering::normalize_bullet_glyph("\u{F0A7}"), "▪");
    assert_eq!(docx4_numbering::normalize_bullet_glyph("\u{F0D8}"), "◆");
    assert_eq!(docx4_numbering::normalize_bullet_glyph("\u{F0FC}"), "✓");
    assert_eq!(docx4_numbering::normalize_bullet_glyph("o"), "◦");
    assert_eq!(docx4_numbering::normalize_bullet_glyph(""), "•");
}

#[test]
fn numbering_start_override_and_lvl_def_override_merge_through_style_link() {
    let mut builder = NumberingBuilder::new();
    let base = AbstractNumBuilder::new(1)
        .style_link("CustomStyle")
        .level(
            NumLevelBuilder::new(0)
                .num_fmt(NumFmt::Decimal)
                .lvl_text("%1.")
                .build(),
        )
        .build();
    let child = AbstractNumBuilder::new(2)
        .num_style_link("CustomStyle")
        .build();
    builder.add_abstract(base);
    builder.add_abstract(child);
    builder.add_num(NumInstanceBuilder::new(1, 1).build());
    let ovr_lvl = NumLevelBuilder::new(0)
        .num_fmt(NumFmt::LowerRoman)
        .lvl_text("(%1)")
        .build();
    builder.add_num(
        NumInstanceBuilder::new(2, 2)
            .start_override(0, 3)
            .level_override(ovr_lvl)
            .build(),
    );
    let sheet = builder.build();

    let mut resolver = NumberingStyleResolver::new();
    resolver.register_numbering_style("CustomStyle", 1);
    let mut eval = NumberingEvaluator::new();
    let marker = eval
        .next_marker_linked(&sheet, &resolver, 2, 0)
        .unwrap()
        .unwrap();
    assert_eq!(marker.text, "(iii)");
}

#[test]
fn numbering_style_resolver_detects_missing_num_abstract_and_linked_style() {
    let mut builder = NumberingBuilder::new();
    builder.add_abstract(
        AbstractNumBuilder::new(1)
            .num_style_link("GhostStyle")
            .build(),
    );
    builder.add_num(NumInstanceBuilder::new(1, 1).build());
    builder.add_num(NumInstanceBuilder::new(2, 999).build());
    let sheet = builder.build();

    let resolver = NumberingStyleResolver::new();
    assert_eq!(
        resolver.resolve_linked_abstract(&sheet, 777),
        Err(StyleLinkError::MissingNumInstance(777))
    );
    assert_eq!(
        resolver.resolve_linked_abstract(&sheet, 2),
        Err(StyleLinkError::MissingAbstractNum(999))
    );
    assert_eq!(
        resolver.resolve_linked_abstract(&sheet, 1),
        Err(StyleLinkError::MissingLinkedStyle("GhostStyle".to_string()))
    );
    assert_eq!(resolver.validate_sheet_links(&sheet).len(), 2);
}

#[test]
fn numbering_builder_decimal_outline_and_from_sheet_mutation_roundtrip() {
    let mut b1 = NumberingBuilder::new();
    let n1 = b1.add_decimal_outline();
    let s1 = b1.build();
    let xml1 = s1.serialize_xml();
    let parsed1 = NumberingSheet::parse_xml(&xml1, &XmlLimits::default()).unwrap();

    let mut b2 = NumberingBuilder::from_sheet(parsed1);
    let n2 = b2.add_korean_legal_clause();
    assert_ne!(n1, n2);
    let s2 = b2.build();
    let xml2 = s2.serialize_xml();
    let parsed2 = NumberingSheet::parse_xml(&xml2, &XmlLimits::default()).unwrap();
    assert!(parsed2.nums.contains_key(&n1));
    assert!(parsed2.nums.contains_key(&n2));
}

#[test]
fn numbering_indent_direct_first_line_and_explicit_tab_grid_fallback() {
    let mut input = ListIndentInput {
        ilvl: 0,
        direct_indent_left: Some(Twip(720)),
        direct_indent_first_line: Some(Twip(200)),
        suffix: LevelSuffix::Tab,
        default_tab_stop: Some(Twip(720)),
        ..ListIndentInput::default()
    };
    let res = resolve_list_indent(input, Twip(120), Twip(80), &[]);
    assert_eq!(res.marker_start_x, Twip(920));
    assert_eq!(res.first_line_text_x, Twip(1440));

    input.suffix = LevelSuffix::Nothing;
    let none_res = resolve_list_indent(input, Twip(120), Twip(80), &[]);
    assert_eq!(none_res.first_line_text_x, Twip(1040));
    assert_eq!(none_res.suffix_advance, Twip(0));
}

#[test]
fn numbering_outline_tracker_handles_list_switches_and_deep_resets() {
    let mut tracker = ListOutlineTracker::new();
    let a0 = tracker.push_item(1, 0);
    assert_eq!(a0.depth_delta, 1);
    let a1 = tracker.push_item(1, 1);
    assert_eq!(a1.depth_delta, 1);
    assert_eq!(tracker.active_mask(), 0b11);

    let b0 = tracker.push_item(2, 0);
    assert_eq!(b0.sibling_index, 1);
    assert_eq!(tracker.active_mask(), 0b1);
    tracker.reset();
    assert_eq!(tracker.active_mask(), 0);
}
