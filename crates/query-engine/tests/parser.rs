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
