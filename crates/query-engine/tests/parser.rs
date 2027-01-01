use ffinder_query_engine::{
    DatePredicate, FieldPredicate, ParsedQuery, QueryDiagnostic, QueryDiagnosticKind,
    QueryPredicate, RangeOperator, SizePredicate, parse_query,
};

#[test]
fn parser_accepts_literals_phrases_implicit_and_and_negation() {
    let parsed = parse_query(r#"report "annual budget" -draft NOT temp"#).expect("query parses");

    assert_eq!(
        parsed,
        ParsedQuery::new(vec![
            QueryPredicate::literal("report"),
            QueryPredicate::phrase("annual budget"),
            QueryPredicate::negated(QueryPredicate::literal("draft")),
            QueryPredicate::negated(QueryPredicate::literal("temp")),
        ])
    );
}

#[test]
fn parser_accepts_mvp_fields_and_size_ranges() {
    let parsed =
        parse_query(r#"ext:rs path:"src/core" type:file size:100..200 modified:>=2026-07-03"#)
            .expect("query parses");

    assert_eq!(
        parsed,
        ParsedQuery::new(vec![
            QueryPredicate::field(FieldPredicate::extension("rs")),
            QueryPredicate::field(FieldPredicate::path("src/core")),
            QueryPredicate::field(FieldPredicate::item_type_file()),
            QueryPredicate::field(FieldPredicate::size(SizePredicate::range_inclusive(
                100, 200
            ))),
            QueryPredicate::field(FieldPredicate::modified(DatePredicate::Compare {
                op: RangeOperator::Gte,
                yyyymmdd: 20260703,
            })),
        ])
    );
}

#[test]
fn parser_accepts_quoted_field_values_with_spaces() {
    let parsed = parse_query(r#"path:"Program Files/FFinder" ext:rs"#).expect("query parses");

    assert_eq!(
        parsed,
        ParsedQuery::new(vec![
            QueryPredicate::field(FieldPredicate::path("Program Files/FFinder")),
            QueryPredicate::field(FieldPredicate::extension("rs")),
        ])
    );
}

#[test]
fn parser_accepts_bounded_regex_field_values() {
    let parsed = parse_query(r#"regex:"^report-[0-9]+\.txt$" -regex:temp"#).expect("query parses");

    assert_eq!(
        parsed,
        ParsedQuery::new(vec![
            QueryPredicate::regex(r"^report-[0-9]+\.txt$"),
            QueryPredicate::negated(QueryPredicate::regex("temp")),
        ])
    );
}

#[test]
fn parser_reports_deterministic_diagnostics() {
    assert_eq!(
        parse_query("").unwrap_err(),
        QueryDiagnostic::new(QueryDiagnosticKind::EmptyQuery, 0, 0)
    );
    assert_eq!(
        parse_query("\"unterminated").unwrap_err(),
        QueryDiagnostic::new(QueryDiagnosticKind::UnterminatedQuote, 0, 13)
    );
    let attached_quote_err = parse_query("path:\"unterminated value").unwrap_err();
    assert_eq!(
        attached_quote_err.kind(),
        QueryDiagnosticKind::UnterminatedQuote
    );
    assert_eq!(attached_quote_err.span_start(), 5);
    assert_eq!(attached_quote_err.span_end(), 24);
    assert_eq!(
        parse_query("owner:nk").unwrap_err(),
        QueryDiagnostic::new(QueryDiagnosticKind::UnknownField, 0, 5)
    );
    assert_eq!(
        parse_query("-").unwrap_err(),
        QueryDiagnostic::new(QueryDiagnosticKind::MissingNegatedTerm, 0, 1)
    );
    assert_eq!(
        parse_query("ext:").unwrap_err(),
        QueryDiagnostic::new(QueryDiagnosticKind::EmptyFieldValue, 0, 4)
    );
    assert_eq!(
        parse_query("size:abc").unwrap_err(),
        QueryDiagnostic::new(QueryDiagnosticKind::InvalidFieldValue, 0, 8)
    );
    assert_eq!(
        parse_query("regex:*unterminated").unwrap_err().kind(),
        QueryDiagnosticKind::InvalidFieldValue
    );
    assert_eq!(
        parse_query(&format!("regex:{}", "a".repeat(129)))
            .unwrap_err()
            .kind(),
        QueryDiagnosticKind::InvalidFieldValue
    );
    assert_eq!(
        parse_query("type:folder").expect("directory alias parses"),
        ParsedQuery::new(vec![QueryPredicate::field(
            FieldPredicate::item_type_folder()
        )])
    );
}

#[test]
fn parser_negates_quoted_terms_with_spaces() {
    let parsed = parse_query(r#"-"annual budget" -path:"Program Files" report"#).unwrap();
    assert_eq!(
        parsed,
        ParsedQuery::new(vec![
            QueryPredicate::negated(QueryPredicate::phrase("annual budget")),
            QueryPredicate::negated(QueryPredicate::field(FieldPredicate::path("Program Files"))),
            QueryPredicate::literal("report"),
        ])
    );
}

#[test]
fn parser_accepts_quotes_around_every_field_value() {
    for (quoted, plain) in [
        (r#"type:"folder""#, "type:folder"),
        (r#"size:">=5MB""#, "size:>=5MB"),
        (r#"modified:"2026-07-03""#, "modified:2026-07-03"),
    ] {
        assert_eq!(parse_query(quoted), parse_query(plain), "{quoted}");
        assert!(parse_query(plain).is_ok());
    }
}

#[test]
fn parser_rejects_dates_that_are_not_digits() {
    for date in [
        "\u{20ac}\u{20ac}\u{20ac}x",
        "+026-07-03",
        "2026-+7-03",
        "2026/07/03",
    ] {
        let error = parse_query(&format!("modified:{date}")).unwrap_err();
        assert_eq!(error.kind(), QueryDiagnosticKind::InvalidFieldValue);
    }
}

#[test]
fn split_local_terms_preserves_metadata_spans() {
    use ffinder_query_engine::{
        ClientQuerySplit, LocalDiagnosticKind, rewrite_relative_dates, split_client_query,
    };

    // Quoted literals and metadata field values containing tag:/content: stay ordinary.
    assert!(matches!(
        split_client_query(r#""tag:work" -draft"#),
        ClientQuerySplit::Ordinary
    ));
    assert!(matches!(
        split_client_query(r#""content:x""#),
        ClientQuerySplit::Ordinary
    ));
    assert!(matches!(
        split_client_query(r#"path:"folder tag:x""#),
        ClientQuerySplit::Ordinary
    ));
    // Existing public parse_query still treats tag:/content: as UnknownField.
    assert_eq!(
        parse_query("tag:work").unwrap_err().kind(),
        QueryDiagnosticKind::UnknownField
    );

    // Valid local clauses preserve metadata byte-for-byte.
    let ClientQuerySplit::Local(q1) = split_client_query(r#"tag:"Tax 2026" ext:pdf"#) else {
        panic!("expected local split");
    };
    assert_eq!(q1.metadata_query, "ext:pdf");
    assert_eq!(q1.tags.len(), 1);
    assert_eq!(q1.tags[0].value, "Tax 2026");
    assert!(q1.content.is_none());

    let ClientQuerySplit::Local(q2) = split_client_query("tag:work tag:legal") else {
        panic!("expected local split");
    };
    assert_eq!(q2.metadata_query, "");
    assert_eq!(q2.tags.len(), 2);
    assert_eq!(q2.tags[0].value, "work");
    assert_eq!(q2.tags[1].value, "legal");

    let ClientQuerySplit::Local(q3) = split_client_query(r#"content:"red fox" tag:work ext:txt"#)
    else {
        panic!("expected local split");
    };
    assert_eq!(q3.metadata_query, "ext:txt");
    assert_eq!(q3.tags[0].value, "work");
    assert_eq!(q3.content.as_ref().unwrap().value, "red fox");

    // Multibyte UTF-8 spans are exact byte offsets.
    let mb = r#"café tag:"Tax 2026""#;
    let ClientQuerySplit::Local(qmb) = split_client_query(mb) else {
        panic!("expected local split");
    };
    assert_eq!(qmb.metadata_query, "café");
    assert_eq!(
        &mb[qmb.tags[0].span_start..qmb.tags[0].span_end],
        r#"tag:"Tax 2026""#
    );

    // Incomplete, malformed, negated, and duplicate content clauses fail closed.
    for bad_incomplete in [
        "tag:",
        "content:",
        r#"tag:""#,
        r#"content:""#,
        r#"content:"unclosed"#,
    ] {
        assert!(
            matches!(
                split_client_query(bad_incomplete),
                ClientQuerySplit::Incomplete(_)
            ),
            "{bad_incomplete}"
        );
    }
    for bad_neg in [
        "-tag:x",
        "- content:x",
        r#"NOT tag:"two words""#,
        "NOT content:x",
    ] {
        let ClientQuerySplit::Diagnostic(diag) = split_client_query(bad_neg) else {
            panic!("expected diagnostic for {bad_neg}");
        };
        assert_eq!(
            diag.kind,
            LocalDiagnosticKind::NegatedLocalField,
            "{bad_neg}"
        );
    }
    assert!(matches!(
        split_client_query(r#"content:"a" content:"b""#),
        ClientQuerySplit::Diagnostic(d) if d.kind == LocalDiagnosticKind::DuplicateContent
    ));
    assert!(matches!(
        split_client_query(r#"tag:"a"b"#),
        ClientQuerySplit::Diagnostic(d) if d.kind == LocalDiagnosticKind::MalformedValue
    ));
    assert!(matches!(
        split_client_query("content:\"line1\nline2\""),
        ClientQuerySplit::Diagnostic(d) if d.kind == LocalDiagnosticKind::MalformedValue
    ));
    assert!(matches!(
        split_client_query(&format!("content:{}", "a".repeat(4097))),
        ClientQuerySplit::Diagnostic(d) if d.kind == LocalDiagnosticKind::QueryTooLong
    ));

    // Relative date rewriting freezes today's range and keeps other spans exact.
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
    let rewritten =
        rewrite_relative_dates(r#"report "my week" modified:week -modified:today"#, today).unwrap();
    assert_eq!(
        rewritten,
        r#"report "my week" modified:2026-12-24..2026-12-30 -modified:2026-12-30..2026-12-30"#
    );
}

#[test]
fn folder_filters_need_a_full_path() {
    for query in [
        "in:Work",
        "within:Work",
        "-within:Work",
        "within:./Work",
        "within:/Work",
        "within:C:Work",
        "a within:\"My Work\"",
    ] {
        let error = parse_query(query).expect_err(query);
        assert_eq!(error.kind(), QueryDiagnosticKind::RelativeFolder, "{query}");
        assert!(error.kind().to_string().contains("full folder path"));
    }
    for query in [
        "in:C:",
        "within:c:/",
        "within:C:\\Work",
        "within:\"C:/My Work/\"",
        "within:\\\\server\\share",
        "within://server/share/Work",
    ] {
        assert!(parse_query(query).is_ok(), "{query}");
    }
}
