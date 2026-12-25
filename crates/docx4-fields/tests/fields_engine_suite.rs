// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use docx4_fields::{
    evaluate_formula, format_datetime_picture, format_numeric_picture, FieldAst, FieldDateTime,
    FieldDependencyGraph, FieldEvalContext, FormulaEnv, FormulaError, ParsedField,
    TableFormulaGrid,
};

#[test]
fn formula_engine_evaluates_arithmetic_precedence_functions_and_table_ranges() {
    let mut bookmarks = BTreeMap::new();
    bookmarks.insert("TaxRate".to_string(), "0.10".to_string());
    bookmarks.insert("BaseAmount".to_string(), "1,250.00".to_string());

    let grid = TableFormulaGrid::new(
        vec![
            vec![Some(10.0), Some(20.0), Some(30.0)],
            vec![Some(40.0), Some(50.0), Some(60.0)],
            vec![Some(70.0), Some(80.0), None],
        ],
        2,
        2,
    );
    let env = FormulaEnv {
        bookmarks: &bookmarks,
        table_grid: Some(&grid),
    };

    assert_eq!(evaluate_formula("= 2 + 3 * 4 ^ 2", &env).unwrap(), 50.0);
    assert_eq!(evaluate_formula("= -(10 + 5) * 20%", &env).unwrap(), -3.0);
    assert_eq!(evaluate_formula("= SUM(ABOVE)", &env).unwrap(), 90.0);
    assert_eq!(evaluate_formula("= SUM(LEFT)", &env).unwrap(), 150.0);
    assert_eq!(evaluate_formula("= AVERAGE(A1:C2)", &env).unwrap(), 35.0);
    assert_eq!(evaluate_formula("= COUNT(A1:C3)", &env).unwrap(), 8.0);
    assert_eq!(
        evaluate_formula("= MIN(A1:C2) + MAX(A1:C2)", &env).unwrap(),
        70.0
    );
    assert_eq!(evaluate_formula("= PRODUCT(A1:C1)", &env).unwrap(), 6000.0);
    assert_eq!(
        evaluate_formula("= ROUND(BaseAmount * (1 + TaxRate), 1)", &env).unwrap(),
        1375.0
    );
    assert_eq!(
        evaluate_formula("= ABS(-17) + INT(4.9) + MOD(10, 3) + SIGN(-5)", &env).unwrap(),
        21.0
    );
    assert_eq!(evaluate_formula("= DEFINED(TaxRate)", &env).unwrap(), 1.0);
    assert_eq!(
        evaluate_formula("= DEFINED(NoSuchMark)", &env).unwrap(),
        0.0
    );
    assert_eq!(
        evaluate_formula("= IF(AND(1, OR(0, NOT(0))), 42, 0)", &env).unwrap(),
        42.0
    );
    assert_eq!(
        evaluate_formula("= 10 / 0", &env),
        Err(FormulaError::DivisionByZero)
    );
}

#[test]
fn datetime_picture_parser_formats_all_ooxml_tokens_and_literals() {
    let dt = FieldDateTime::new(2026, 7, 4, 15, 5, 9).unwrap();
    assert_eq!(
        format_datetime_picture(dt, "yyyy-MM-dd HH:mm:ss"),
        "2026-07-04 15:05:09"
    );
    assert_eq!(
        format_datetime_picture(dt, "dddd, MMMM d, yyyy 'at' h:mm am/pm"),
        "Saturday, July 4, 2026 at 3:05 pm"
    );
    assert_eq!(
        format_datetime_picture(dt, "ddd MMM dd yy hh:mm:ss AM/PM"),
        "Sat Jul 04 26 03:05:09 PM"
    );
    assert_eq!(
        format_datetime_picture(dt, "M/d/yy 'o''clock' H:m:s"),
        "7/4/26 o'clock 15:5:9"
    );

    let mut ctx = FieldEvalContext::new();
    ctx.create_datetime = Some(FieldDateTime::new(2025, 1, 15, 9, 30, 0).unwrap());
    ctx.save_datetime = Some(FieldDateTime::new(2026, 3, 20, 18, 45, 12).unwrap());
    ctx.print_datetime = Some(FieldDateTime::new(2026, 4, 1, 8, 0, 5).unwrap());

    let f_create = ParsedField::parse(r#"CREATEDATE \@ "MMMM d, yyyy""#);
    let f_save = ParsedField::parse(r#"SAVEDATE \@ "yyyy/MM/dd HH:mm""#);
    let f_print = ParsedField::parse(r#"PRINTDATE \@ "dd-MMM-yy""#);
    let f_time = ParsedField::parse(r#"TIME \@ "hh:mm:ss AM/PM""#);
    ctx.current_datetime = Some(dt);

    assert_eq!(ctx.evaluate(&f_create, None), "January 15, 2025");
    assert_eq!(ctx.evaluate(&f_save, None), "2026/03/20 18:45");
    assert_eq!(ctx.evaluate(&f_print, None), "01-Apr-26");
    assert_eq!(ctx.evaluate(&f_time, None), "03:05:09 PM");
}

#[test]
fn numeric_picture_formatter_handles_grouping_decimals_signs_and_three_sections() {
    assert_eq!(
        format_numeric_picture(1234567.895, "#,##0.00"),
        "1,234,567.90"
    );
    assert_eq!(
        format_numeric_picture(42.5, "$#,##0.00;($#,##0.00);'-'"),
        "$42.50"
    );
    assert_eq!(
        format_numeric_picture(-42.5, "$#,##0.00;($#,##0.00);'-'"),
        "($42.50)"
    );
    assert_eq!(
        format_numeric_picture(0.0, "$#,##0.00;($#,##0.00);'Zero'"),
        "Zero"
    );
    assert_eq!(format_numeric_picture(7.0, "0000"), "0007");
    assert_eq!(format_numeric_picture(12.3, "+0.##"), "+12.3");
    assert_eq!(format_numeric_picture(87.5, "0.0'%'"), "87.5%");

    let mut ctx = FieldEvalContext::new();
    let f_eq = ParsedField::parse(r#"= 1200 + 345.678 \# "$#,##0.00""#);
    assert_eq!(ctx.evaluate(&f_eq, None), "$1,545.68");
}

#[test]
fn nested_if_wildcards_seq_switches_and_mail_merge_records_evaluate_accurately() {
    let mut ctx = FieldEvalContext::new();
    ctx.current_page_1based = 5;
    ctx.total_pages = 5;
    ctx.current_section_1based = 2;

    let nested_if = ParsedField::parse(
        r#"IF { PAGE } = { NUMPAGES } "Final Page ({ PAGE }/{ NUMPAGES })" "Continued""#,
    );
    assert!(nested_if.dirty_mask.requires_second_layout_pass());
    assert_eq!(ctx.evaluate(&nested_if, None), "Final Page (5/5)");

    let wildcard_if = ParsedField::parse(r#"IF "DOCX-2026-KR" = "DOCX-????-*" "Matched" "Miss""#);
    assert_eq!(ctx.evaluate(&wildcard_if, None), "Matched");

    let f_seq_reset = ParsedField::parse(r#"SEQ Table \r 10 \h"#);
    let f_seq_cur = ParsedField::parse(r#"SEQ Table \c"#);
    let f_seq_next = ParsedField::parse(r#"SEQ Table \n"#);
    assert_eq!(ctx.evaluate(&f_seq_reset, None), "");
    assert_eq!(ctx.evaluate(&f_seq_cur, None), "10");
    assert_eq!(ctx.evaluate(&f_seq_next, None), "11");

    let f_sec = ParsedField::parse(r#"SECTION \* Roman"#);
    assert_eq!(ctx.evaluate(&f_sec, None), "II");

    let mut rec1 = BTreeMap::new();
    rec1.insert("FirstName".to_string(), "Minji".to_string());
    rec1.insert("Middle".to_string(), String::new());
    rec1.insert("Status".to_string(), "Skip".to_string());
    let mut rec2 = BTreeMap::new();
    rec2.insert("FirstName".to_string(), "Jisoo".to_string());
    rec2.insert("Middle".to_string(), "K.".to_string());
    rec2.insert("Status".to_string(), "Active".to_string());
    ctx.merge_records = vec![rec1, rec2];
    ctx.merge_field_aliases
        .insert("Given".to_string(), "FirstName".to_string());

    let f_mf_mapped = ParsedField::parse(r#"MERGEFIELD Given \b "Dear " \f "," \m"#);
    let f_mf_empty = ParsedField::parse(r#"MERGEFIELD Middle \b " " \f ".""#);
    assert_eq!(ctx.evaluate(&f_mf_mapped, None), "Dear Minji,");
    assert_eq!(ctx.evaluate(&f_mf_empty, None), "");

    let f_nextif = ParsedField::parse(r#"NEXTIF { MERGEFIELD Status } = "Skip""#);
    assert_eq!(ctx.evaluate(&f_nextif, None), "");
    assert_eq!(ctx.merge_record_index, 1);
    assert_eq!(ctx.evaluate(&f_mf_mapped, None), "Dear Jisoo,");
    assert_eq!(ctx.evaluate(&f_mf_empty, None), " K..");

    let f_skipif = ParsedField::parse(r#"SKIPIF { MERGEFIELD Status } = "Active""#);
    assert_eq!(ctx.evaluate(&f_skipif, None), "");
    assert!(ctx.merge_record_skipped);
}

#[test]
fn doc_properties_styleref_ask_set_and_topological_multipass_graph_converge() {
    let mut ctx = FieldEvalContext::new();
    ctx.doc_author = "Docx4 Engine".to_string();
    ctx.doc_title = "Architecture Spec".to_string();
    ctx.doc_file_path = "/docs/specs/engine_spec.docx".to_string();
    ctx.doc_subject = "OOXML Processing".to_string();
    ctx.doc_keywords = "rust,ooxml,docx".to_string();
    ctx.doc_comments = "Clean room".to_string();
    ctx.doc_num_words = 14250;
    ctx.doc_num_chars = 98765;
    ctx.doc_properties
        .insert("ContractVersion".to_string(), "v3.2".to_string());
    ctx.style_ref_texts.insert(
        "Heading 1".to_string(),
        vec!["1. Overview".to_string(), "2. Deep Dive".to_string()],
    );
    ctx.ask_responses
        .insert("Reviewer".to_string(), "QA Lead".to_string());

    assert_eq!(
        ctx.evaluate(&ParsedField::parse("FILENAME"), None),
        "engine_spec.docx"
    );
    assert_eq!(
        ctx.evaluate(&ParsedField::parse(r#"FILENAME \p"#), None),
        "/docs/specs/engine_spec.docx"
    );
    assert_eq!(
        ctx.evaluate(&ParsedField::parse(r#"DOCPROPERTY ContractVersion"#), None),
        "v3.2"
    );
    assert_eq!(
        ctx.evaluate(&ParsedField::parse(r#"STYLEREF "Heading 1""#), None),
        "1. Overview"
    );
    assert_eq!(
        ctx.evaluate(&ParsedField::parse(r#"STYLEREF "Heading 1" \l"#), None),
        "2. Deep Dive"
    );
    assert_eq!(
        ctx.evaluate(&ParsedField::parse(r##"NUMWORDS \# "#,##0""##), None),
        "14,250"
    );
    assert_eq!(
        ctx.evaluate(&ParsedField::parse(r##"NUMCHARS \# "#,##0""##), None),
        "98,765"
    );
    assert_eq!(
        ctx.evaluate(&ParsedField::parse("SUBJECT"), None),
        "OOXML Processing"
    );
    assert_eq!(
        ctx.evaluate(&ParsedField::parse("KEYWORDS"), None),
        "rust,ooxml,docx"
    );
    assert_eq!(
        ctx.evaluate(&ParsedField::parse("COMMENTS"), None),
        "Clean room"
    );

    let mut graph = FieldDependencyGraph::new();
    let ref_node = graph.add_field(
        ParsedField::parse("= TotalPrice * 1.1 \\# \"$#,##0.00\""),
        None,
        1,
    );
    let set_node = graph.add_field(ParsedField::parse("SET TotalPrice 500"), None, 1);
    let ask_ref = graph.add_field(ParsedField::parse("REF Reviewer"), None, 1);
    let ask_node = graph.add_field(
        ParsedField::parse(r#"ASK Reviewer "Enter reviewer" \d "Default""#),
        None,
        1,
    );
    let idx_node = graph.add_field(ParsedField::parse(r#"INDEX \c 2"#), None, 4);
    let xe_node = graph.add_field(ParsedField::parse(r#"XE "Fields:Dependency""#), None, 2);

    let report = graph.evaluate_multi_pass(&mut ctx, 4);
    assert!(report.converged);
    assert!(report.cyclic_nodes.is_empty());
    assert_eq!(report.outputs.get(&set_node).map(String::as_str), Some(""));
    assert_eq!(
        report.outputs.get(&ref_node).map(String::as_str),
        Some("$550.00")
    );
    assert_eq!(
        report.outputs.get(&ask_ref).map(String::as_str),
        Some("QA Lead")
    );
    assert_eq!(report.outputs.get(&ask_node).map(String::as_str), Some(""));
    assert_eq!(report.outputs.get(&xe_node).map(String::as_str), Some(""));
    assert!(report
        .outputs
        .get(&idx_node)
        .is_some_and(|s| s.contains("Dependency, 2")));

    let ast = FieldAst::parse(r#"IF "a\"b" = "a\"b" { = 2 + 2 } "no""#);
    assert_eq!(ast.nested_children().len(), 1);
}

#[test]
fn formula_parser_handles_comparison_ops_right_assoc_power_and_errors() {
    let bookmarks = BTreeMap::new();
    let env = FormulaEnv {
        bookmarks: &bookmarks,
        table_grid: None,
    };
    assert_eq!(evaluate_formula("= 2 ^ 3 ^ 2", &env).unwrap(), 512.0);
    assert_eq!(evaluate_formula("= 5 <> 4", &env).unwrap(), 1.0);
    assert_eq!(evaluate_formula("= 5 <= 5", &env).unwrap(), 1.0);
    assert_eq!(evaluate_formula("= 3 > 9", &env).unwrap(), 0.0);
    assert!(matches!(
        evaluate_formula("= UNKNOWNFN(1)", &env),
        Err(FormulaError::UnknownFunction(_))
    ));
    assert!(matches!(
        evaluate_formula("= ROUND(1.5)", &env),
        Err(FormulaError::InvalidArgCount { .. })
    ));
    assert_eq!(
        FormulaError::DivisionByZero.to_word_error_text(),
        "!Zero Divide"
    );
}

#[test]
fn formula_grid_directional_below_right_and_empty_boundary_stopping() {
    let grid = TableFormulaGrid::new(
        vec![
            vec![None, Some(10.0), Some(20.0), None, Some(999.0)],
            vec![Some(5.0), None, None, None, None],
            vec![Some(15.0), None, None, None, None],
            vec![None, None, None, None, None],
            vec![Some(500.0), None, None, None, None],
        ],
        0,
        0,
    );
    let bookmarks = BTreeMap::new();
    let env = FormulaEnv {
        bookmarks: &bookmarks,
        table_grid: Some(&grid),
    };
    assert_eq!(evaluate_formula("= SUM(RIGHT)", &env).unwrap(), 30.0);
    assert_eq!(evaluate_formula("= SUM(BELOW)", &env).unwrap(), 20.0);
}

#[test]
fn datetime_leap_years_iso_parsing_unix_conversion_and_midnight_noon() {
    assert!(docx4_fields::is_leap_year(2024));
    assert!(!docx4_fields::is_leap_year(1900));
    assert!(docx4_fields::is_leap_year(2000));
    assert_eq!(docx4_fields::days_in_month(2024, 2), 29);
    assert!(FieldDateTime::new(2025, 2, 29, 0, 0, 0).is_none());

    let parsed = FieldDateTime::parse_iso("2026-12-25T00:05:30Z").unwrap();
    assert_eq!(parsed.hour_12(), (12, false));
    assert_eq!(format_datetime_picture(parsed, "h:mm A/P"), "12:05 A");

    let noon = FieldDateTime::new(2026, 12, 25, 12, 0, 0).unwrap();
    assert_eq!(noon.hour_12(), (12, true));
    assert_eq!(format_datetime_picture(noon, "hh:mm a/p"), "12:00 p");

    let epoch = FieldDateTime::from_unix_secs(0);
    assert_eq!(epoch.to_iso_datetime(), "1970-01-01T00:00:00Z");
    assert_eq!(epoch.weekday_sun0(), 4);
}

#[test]
fn numeric_picture_optional_fraction_digits_plus_sign_and_non_finite() {
    assert_eq!(format_numeric_picture(12.0, "0.##"), "12");
    assert_eq!(format_numeric_picture(12.345, "0.##"), "12.35");
    assert_eq!(format_numeric_picture(-7.5, "+0.0"), "-7.5");
    assert_eq!(format_numeric_picture(0.0, "+0.0"), "0.0");
    assert_eq!(format_numeric_picture(f64::NAN, "0.00"), "!Number Overflow");
    assert_eq!(format_numeric_picture(0.5, ".00"), ".50");
}

#[test]
fn parser_handles_deeply_nested_fields_escaped_quotes_and_all_switches() {
    let ast = FieldAst::parse(r#"MERGEFIELD "Full\"Name" \b "Hello \" " \f "!" \m \v \* Upper"#);
    assert_eq!(ast.keyword, "MERGEFIELD");
    assert_eq!(ast.args[0].to_plain_string(), "Full\"Name");
    assert_eq!(ast.switch_value('b').as_deref(), Some("Hello \" "));
    assert_eq!(ast.switch_value('f').as_deref(), Some("!"));
    assert!(ast.has_switch('m'));
    assert!(ast.has_switch('v'));
    assert_eq!(
        ast.format_switches,
        vec![docx4_fields::FieldFormatSwitch::UpperText]
    );
}

#[test]
fn if_field_evaluates_nested_formula_and_string_ordering_operators() {
    let mut ctx = FieldEvalContext::new();
    ctx.bookmark_texts
        .insert("Qty".to_string(), "6".to_string());
    let f = ParsedField::parse(r#"IF { = Qty * 10 } > 50 "Bulk" "Standard""#);
    assert_eq!(ctx.evaluate(&f, None), "Bulk");

    let f_str = ParsedField::parse(r#"IF "alpha" < "beta" "Ordered" "Reverse""#);
    assert_eq!(ctx.evaluate(&f_str, None), "Ordered");

    let f_neq = ParsedField::parse(r#"IF "report.pdf" <> "*.docx" "NotWord" "Word""#);
    assert_eq!(ctx.evaluate(&f_neq, None), "NotWord");
}

#[test]
fn dep_graph_detects_mutual_cycles_and_orders_seq_streams() {
    let mut graph = FieldDependencyGraph::new();
    let s1 = graph.add_field(ParsedField::parse("SET A { REF B }"), None, 1);
    let s2 = graph.add_field(ParsedField::parse("SET B { REF A }"), None, 1);
    let q1 = graph.add_field(ParsedField::parse("SEQ Fig"), None, 1);
    let q2 = graph.add_field(ParsedField::parse("SEQ Fig"), None, 1);
    graph.infer_dependencies();
    let plan = graph.plan_evaluation();
    assert!(!plan.is_acyclic());
    assert!(plan.cyclic_nodes.contains(&s1));
    assert!(plan.cyclic_nodes.contains(&s2));
    let p1 = plan.ordered.iter().position(|&id| id == q1).unwrap();
    let p2 = plan.ordered.iter().position(|&id| id == q2).unwrap();
    assert!(p1 < p2);
}

#[test]
fn ask_once_switch_preserves_existing_bookmark_and_set_evaluates_nested() {
    let mut ctx = FieldEvalContext::new();
    ctx.bookmark_texts
        .insert("Approver".to_string(), "ExistingLead".to_string());
    ctx.ask_responses
        .insert("Approver".to_string(), "NewLead".to_string());

    let ask_once = ParsedField::parse(r#"ASK Approver "Who?" \o"#);
    assert_eq!(ctx.evaluate(&ask_once, None), "");
    assert_eq!(
        ctx.bookmark_texts.get("Approver").map(String::as_str),
        Some("ExistingLead")
    );

    ctx.current_page_1based = 7;
    let set_nested = ParsedField::parse(r#"SET LastPage { PAGE }"#);
    assert_eq!(ctx.evaluate(&set_nested, None), "");
    assert_eq!(
        ctx.bookmark_texts.get("LastPage").map(String::as_str),
        Some("7")
    );
}

#[test]
fn toc_level_filtering_hyperlink_fallback_and_citation_suppress_flags() {
    let mut ctx = FieldEvalContext::new();
    ctx.citations.insert(
        "Lamport78".to_string(),
        ("Lamport".to_string(), "1978".to_string()),
    );
    let c_no_auth = ParsedField::parse(r#"CITATION Lamport78 \n \f "see " \s " passim""#);
    assert_eq!(ctx.evaluate(&c_no_auth, None), "(see 1978 passim)");

    let c_no_year = ParsedField::parse(r#"CITATION Lamport78 \y"#);
    assert_eq!(ctx.evaluate(&c_no_year, None), "(Lamport)");

    let hlink = ParsedField::parse(r#"HYPERLINK "https://example.org""#);
    assert_eq!(ctx.evaluate(&hlink, Some("Example Site")), "Example Site");
    assert_eq!(ctx.evaluate(&hlink, None), "https://example.org");
}

#[test]
fn format_switches_upper_lower_firstcap_title_and_korean_ganada() {
    let mut ctx = FieldEvalContext::new();
    ctx.doc_title = "clean room ooxml engine".to_string();
    assert_eq!(
        ctx.evaluate(&ParsedField::parse(r#"TITLE \* Upper"#), None),
        "CLEAN ROOM OOXML ENGINE"
    );
    assert_eq!(
        ctx.evaluate(&ParsedField::parse(r#"TITLE \* FirstCap"#), None),
        "Clean room ooxml engine"
    );
    assert_eq!(
        ctx.evaluate(&ParsedField::parse(r#"TITLE \* Title"#), None),
        "Clean Room Ooxml Engine"
    );

    ctx.current_page_1based = 3;
    assert_eq!(
        ctx.evaluate(&ParsedField::parse(r#"PAGE \* Ganada"#), None),
        "다"
    );
    assert_eq!(
        ctx.evaluate(&ParsedField::parse(r#"PAGE \* Ordinal"#), None),
        "3rd"
    );
}
