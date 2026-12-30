//! Client-only local clause splitting (`tag:` / `content:`) and relative-date
//! freezing. Ordinary [`parse_query`] behavior is untouched for the service
//! and CLI.

use super::{
    DatePredicate, MAX_QUERY_BYTES, MAX_TOKENS, QueryDiagnostic, QueryDiagnosticKind,
    attached_field_quote_start, parse_query, recent_days,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalClause {
    pub value: String,
    pub span_start: usize,
    pub span_end: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalQuery {
    /// Remaining ordinary metadata query text with spans preserved byte-for-byte.
    pub metadata_query: String,
    /// Mapping chunks `(orig_start, orig_end, meta_start, meta_end)`.
    pub metadata_spans: Vec<(usize, usize, usize, usize)>,
    pub tags: Vec<LocalClause>,
    pub content: Option<LocalClause>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalDiagnosticKind {
    EmptyValue,
    MalformedValue,
    UnterminatedQuote,
    NegatedLocalField,
    DuplicateContent,
    QueryTooLong,
    TooManyTokens,
    Metadata(QueryDiagnosticKind),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalDiagnostic {
    pub kind: LocalDiagnosticKind,
    pub span_start: usize,
    pub span_end: usize,
    pub message: String,
}

impl LocalDiagnostic {
    fn new(kind: LocalDiagnosticKind, span_start: usize, span_end: usize, message: &str) -> Self {
        Self {
            kind,
            span_start,
            span_end,
            message: message.to_owned(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClientQuerySplit {
    Ordinary,
    Local(LocalQuery),
    Incomplete(LocalDiagnostic),
    Diagnostic(LocalDiagnostic),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuerySpanToken {
    pub start: usize,
    pub end: usize,
    pub quoted: bool,
}

/// Tokenizes `input` with the same quoting rules as the ordinary parser plus
/// `tag:` and `content:` attached quotes, returning raw byte spans for
/// span-preserving UI edits (type chips, suggestions, filters).
pub fn scan_client_tokens(input: &str) -> Vec<QuerySpanToken> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut cursor = 0;
    while cursor < input.len() {
        while cursor < input.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= input.len() {
            break;
        }
        let start = cursor;
        if bytes[cursor] == b'-'
            && (bytes.get(cursor + 1) == Some(&b'"')
                || attached_quote_start_any(input, cursor + 1).is_some())
        {
            cursor += 1;
            tokens.push(QuerySpanToken {
                start,
                end: cursor,
                quoted: false,
            });
            continue;
        }
        if let Some(quote_start) = attached_quote_start_any(input, cursor) {
            cursor = quote_start + 1;
            while cursor < input.len() && bytes[cursor] != b'"' {
                cursor += 1;
            }
            let end = if cursor < input.len() {
                cursor += 1;
                cursor
            } else {
                input.len()
            };
            tokens.push(QuerySpanToken {
                start,
                end,
                quoted: false,
            });
            continue;
        }
        if bytes[cursor] == b'"' {
            cursor += 1;
            while cursor < input.len() && bytes[cursor] != b'"' {
                cursor += 1;
            }
            let end = if cursor < input.len() {
                cursor += 1;
                cursor
            } else {
                input.len()
            };
            tokens.push(QuerySpanToken {
                start,
                end,
                quoted: true,
            });
            continue;
        }
        while cursor < input.len() && !bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        tokens.push(QuerySpanToken {
            start,
            end: cursor,
            quoted: false,
        });
    }
    tokens
}

fn attached_quote_start_any(input: &str, cursor: usize) -> Option<usize> {
    attached_field_quote_start(input, cursor).or_else(|| {
        ["tag", "content"].iter().find_map(|field| {
            let prefix = format!("{field}:\"");
            input[cursor..]
                .starts_with(&prefix)
                .then_some(cursor + field.len() + 1)
        })
    })
}

fn local_field_name(raw: &str) -> Option<(&'static str, &str)> {
    if let Some(rest) = raw.strip_prefix("tag:") {
        Some(("tag", rest))
    } else if let Some(rest) = raw.strip_prefix("content:") {
        Some(("content", rest))
    } else {
        None
    }
}

/// Splits GUI-only `tag:` and `content:` clauses from ordinary metadata terms.
/// Never echoes the raw query or values into diagnostic messages.
pub fn split_client_query(input: &str) -> ClientQuerySplit {
    if input.trim().is_empty() {
        return ClientQuerySplit::Ordinary;
    }
    if input.len() > MAX_QUERY_BYTES {
        return ClientQuerySplit::Diagnostic(LocalDiagnostic::new(
            LocalDiagnosticKind::QueryTooLong,
            MAX_QUERY_BYTES,
            input.len(),
            "Query exceeds the 4,096-byte limit.",
        ));
    }

    let bytes = input.as_bytes();
    let mut cursor = 0;
    let mut token_count = 0usize;
    let mut metadata_parts: Vec<(usize, usize)> = Vec::new();
    let mut tags: Vec<LocalClause> = Vec::new();
    let mut content: Option<LocalClause> = None;
    let mut saw_local = false;
    let mut pending_negation: Option<(usize, usize)> = None;

    while cursor < input.len() {
        while cursor < input.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= input.len() {
            break;
        }
        let start = cursor;
        token_count += 1;
        if token_count > MAX_TOKENS {
            return ClientQuerySplit::Diagnostic(LocalDiagnostic::new(
                LocalDiagnosticKind::TooManyTokens,
                start,
                input.len(),
                "Query exceeds the 256-token limit.",
            ));
        }

        // Standalone negation (`-` before quote/field, or `NOT`).
        if bytes[cursor] == b'-'
            && (bytes.get(cursor + 1) == Some(&b'"')
                || attached_quote_start_any(input, cursor + 1).is_some())
        {
            pending_negation = Some((start, start + 1));
            cursor += 1;
            continue;
        }

        if let Some(neg_start) = bytes[cursor]
            .eq(&b'-')
            .then_some(start)
            .filter(|_| local_field_name(&input[cursor + 1..]).is_some())
        {
            let mut end = cursor + 1;
            if let Some(q) = attached_quote_start_any(input, end) {
                end = q + 1;
                while end < input.len() && bytes[end] != b'"' {
                    end += 1;
                }
                if end < input.len() {
                    end += 1;
                }
            }
            while end < input.len() && !bytes[end].is_ascii_whitespace() {
                end += 1;
            }
            return ClientQuerySplit::Diagnostic(LocalDiagnostic::new(
                LocalDiagnosticKind::NegatedLocalField,
                neg_start,
                end,
                "Negating tag: or content: filters is not supported.",
            ));
        }

        // Quoted literal phrase (`"tag:work"` stays ordinary).
        if bytes[cursor] == b'"' {
            cursor += 1;
            while cursor < input.len() && bytes[cursor] != b'"' {
                cursor += 1;
            }
            if cursor >= input.len() {
                // Leave unterminated ordinary quotes to ordinary parser unless local clauses exist.
                if saw_local {
                    return ClientQuerySplit::Incomplete(LocalDiagnostic::new(
                        LocalDiagnosticKind::UnterminatedQuote,
                        start,
                        input.len(),
                        "Close the quotation mark.",
                    ));
                }
                return ClientQuerySplit::Ordinary;
            }
            let end = cursor + 1;
            cursor = end;
            let chunk_start = pending_negation.take().map_or(start, |(s, _)| s);
            metadata_parts.push((chunk_start, end));
            continue;
        }

        // Attached-quote local clause (`tag:"..."` or `content:"..."`).
        if let Some((field, value_rest)) = local_field_name(&input[start..]) {
            saw_local = true;
            if let Some((neg_start, _)) = pending_negation.take() {
                let mut end = start + field.len() + 1;
                if value_rest.starts_with('"') {
                    end += 1;
                    while end < input.len() && bytes[end] != b'"' {
                        end += 1;
                    }
                    if end < input.len() {
                        end += 1;
                    }
                }
                while end < input.len() && !bytes[end].is_ascii_whitespace() {
                    end += 1;
                }
                return ClientQuerySplit::Diagnostic(LocalDiagnostic::new(
                    LocalDiagnosticKind::NegatedLocalField,
                    neg_start,
                    end,
                    "Negating tag: or content: filters is not supported.",
                ));
            }
            let value_start = start + field.len() + 1;
            let (value, end) = if value_rest.starts_with('"') {
                let mut pos = value_start + 1;
                while pos < input.len() && bytes[pos] != b'"' {
                    pos += 1;
                }
                if pos >= input.len() {
                    return ClientQuerySplit::Incomplete(LocalDiagnostic::new(
                        LocalDiagnosticKind::UnterminatedQuote,
                        value_start,
                        input.len(),
                        "Close the quotation mark for this filter.",
                    ));
                }
                let close = pos;
                let after = close + 1;
                if after < input.len() && !bytes[after].is_ascii_whitespace() {
                    let mut bad_end = after;
                    while bad_end < input.len() && !bytes[bad_end].is_ascii_whitespace() {
                        bad_end += 1;
                    }
                    return ClientQuerySplit::Diagnostic(LocalDiagnostic::new(
                        LocalDiagnosticKind::MalformedValue,
                        start,
                        bad_end,
                        "Put a space after the closing quotation mark.",
                    ));
                }
                (&input[value_start + 1..close], after)
            } else {
                let mut pos = value_start;
                while pos < input.len() && !bytes[pos].is_ascii_whitespace() {
                    pos += 1;
                }
                let bare = &input[value_start..pos];
                if bare.contains('"') {
                    return ClientQuerySplit::Diagnostic(LocalDiagnostic::new(
                        LocalDiagnosticKind::MalformedValue,
                        start,
                        pos,
                        "Quotes inside a filter value must surround the whole value.",
                    ));
                }
                (bare, pos)
            };
            cursor = end;
            if value.is_empty() {
                return ClientQuerySplit::Incomplete(LocalDiagnostic::new(
                    LocalDiagnosticKind::EmptyValue,
                    start,
                    end,
                    "Enter a value for this filter.",
                ));
            }
            if value.contains(['\r', '\n']) {
                return ClientQuerySplit::Diagnostic(LocalDiagnostic::new(
                    LocalDiagnosticKind::MalformedValue,
                    start,
                    end,
                    "Filter values must stay on one line.",
                ));
            }
            let clause = LocalClause {
                value: value.to_owned(),
                span_start: start,
                span_end: end,
            };
            if field == "tag" {
                tags.push(clause);
            } else {
                if content.is_some() {
                    return ClientQuerySplit::Diagnostic(LocalDiagnostic::new(
                        LocalDiagnosticKind::DuplicateContent,
                        start,
                        end,
                        "Use only one content: filter per search.",
                    ));
                }
                content = Some(clause);
            }
            continue;
        }

        // Attached-quote ordinary metadata field (e.g. path:"folder tag:x").
        if let Some(quote_start) = attached_field_quote_start(input, start) {
            cursor = quote_start + 1;
            while cursor < input.len() && bytes[cursor] != b'"' {
                cursor += 1;
            }
            if cursor >= input.len() {
                if saw_local {
                    return ClientQuerySplit::Incomplete(LocalDiagnostic::new(
                        LocalDiagnosticKind::UnterminatedQuote,
                        quote_start,
                        input.len(),
                        "Close the quotation mark.",
                    ));
                }
                return ClientQuerySplit::Ordinary;
            }
            let end = cursor + 1;
            cursor = end;
            let chunk_start = pending_negation.take().map_or(start, |(s, _)| s);
            metadata_parts.push((chunk_start, end));
            continue;
        }

        // Ordinary bare word / metadata field / `NOT` / `-`.
        while cursor < input.len() && !bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        let end = cursor;
        let word = &input[start..end];
        if word == "NOT" || word == "-" {
            pending_negation = Some((start, end));
            continue;
        }
        let chunk_start = pending_negation.take().map_or(start, |(s, _)| s);
        metadata_parts.push((chunk_start, end));
    }

    if !saw_local {
        return ClientQuerySplit::Ordinary;
    }

    let mut metadata_query = String::new();
    let mut metadata_spans = Vec::new();
    for (orig_start, orig_end) in metadata_parts {
        if !metadata_query.is_empty() {
            metadata_query.push(' ');
        }
        let meta_start = metadata_query.len();
        metadata_query.push_str(&input[orig_start..orig_end]);
        let meta_end = metadata_query.len();
        metadata_spans.push((orig_start, orig_end, meta_start, meta_end));
    }
    if let Some((neg_start, neg_end)) = pending_negation {
        if !metadata_query.is_empty() {
            metadata_query.push(' ');
        }
        let meta_start = metadata_query.len();
        metadata_query.push_str(&input[neg_start..neg_end]);
        let meta_end = metadata_query.len();
        metadata_spans.push((neg_start, neg_end, meta_start, meta_end));
    }

    if !metadata_query.is_empty()
        && let Err(diag) = parse_query(&metadata_query)
    {
        let (orig_start, orig_end) = map_span(&metadata_spans, diag.span_start(), diag.span_end());
        return ClientQuerySplit::Diagnostic(LocalDiagnostic::new(
            LocalDiagnosticKind::Metadata(diag.kind()),
            orig_start,
            orig_end,
            "Check the search filter syntax.",
        ));
    }

    ClientQuerySplit::Local(LocalQuery {
        metadata_query,
        metadata_spans,
        tags,
        content,
    })
}

fn map_span(spans: &[(usize, usize, usize, usize)], start: usize, end: usize) -> (usize, usize) {
    let map_point = |point: usize, is_end: bool| {
        spans
            .iter()
            .find(|(_, _, ms, me)| {
                if is_end {
                    point >= *ms && point <= *me
                } else {
                    point >= *ms && point < *me
                }
            })
            .map_or(point, |(os, _, ms, _)| os + (point - ms))
    };
    let s = map_point(start, false);
    let e = map_point(end, true).max(s);
    (s, e)
}

/// Rewrites relative `modified:` terms (`today`, `yesterday`, `week`, `month`,
/// `year`, bare, quoted, or negated) into inclusive `YYYY-MM-DD..YYYY-MM-DD`
/// endpoints for `today` so multi-page collection stays consistent across
/// midnight.
pub fn rewrite_relative_dates(
    input: &str,
    today: chrono::NaiveDate,
) -> Result<String, QueryDiagnostic> {
    if input.trim().is_empty() {
        return Ok(String::new());
    }
    let _ = parse_query(input)?;
    let tokens = scan_client_tokens(input);
    let mut out = String::with_capacity(input.len());
    let mut last = 0;
    for tok in tokens {
        out.push_str(&input[last..tok.start]);
        let raw = &input[tok.start..tok.end];
        let rewritten = if tok.quoted {
            None
        } else {
            let (prefix, rest) = if let Some(after) = raw.strip_prefix("-modified:") {
                ("-modified:", after)
            } else if let Some(after) = raw.strip_prefix("modified:") {
                ("modified:", after)
            } else {
                ("", "")
            };
            if prefix.is_empty() {
                None
            } else {
                let (quote, word) = match rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                    Some(inner) => ("\"", inner),
                    None => ("", rest),
                };
                recent_days(word, today).and_then(|pred| {
                    let DatePredicate::RangeInclusive { min, max } = pred else {
                        return None;
                    };
                    let fmt =
                        |d: u32| format!("{:04}-{:02}-{:02}", d / 10_000, (d / 100) % 100, d % 100);
                    Some(format!("{prefix}{quote}{}..{}{quote}", fmt(min), fmt(max)))
                })
            }
        };
        if let Some(rep) = rewritten {
            out.push_str(&rep);
        } else {
            out.push_str(raw);
        }
        last = tok.end;
    }
    out.push_str(&input[last..]);
    let _ = parse_query(&out)?;
    Ok(out)
}

#[cfg(test)]
mod fuzz_batch_tests {
    use super::*;

    #[test]
    fn bounded_seeded_local_query_splitter_never_panics() {
        let pieces = [
            " ",
            "\"",
            "-",
            "tag:",
            "content:",
            "ext:rs",
            "size:>1MB",
            "modified:week",
            "abc",
            "日本",
            "\\",
            "\t",
            "NOT",
            "OR",
            "(",
            ")",
            "foo:\"bar\"",
            "tag:\"a b\"",
        ];
        let mut seed = 0xD4B1_0001_CAFE_BABEu64;
        for _ in 0..2_000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let n = ((seed >> 32) as usize) % 10;
            let mut q = String::new();
            for _ in 0..n {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let idx = ((seed >> 40) as usize) % pieces.len();
                q.push_str(pieces[idx]);
            }
            let _ = split_client_query(&q);
        }
    }
}
