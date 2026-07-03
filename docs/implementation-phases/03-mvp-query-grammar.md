# Phase 03 MVP Query Grammar

Status: implementation reference

This document defines FFinder's original reduced MVP query grammar. It is not a compatibility claim with any other search tool.

## Scope

Included:

- bare literals;
- quoted phrases;
- implicit `AND` between terms;
- unary negation with `-` or `NOT`;
- field filters: `ext:`, `path:`, `type:`, `size:`, and `modified:`;
- stable parser diagnostics with source spans.

Deferred:

- `OR`;
- grouping with parentheses;
- regex;
- wildcards;
- content or property fields;
- ranking history.

## Limits

- Maximum query length: 4096 bytes.
- Maximum token count: 256 tokens.
- Maximum phrase length: 1024 bytes.
- Unknown fields are syntax errors.
- Empty queries are syntax errors.
- Unterminated quoted phrases are syntax errors.

## Lexical Rules

Whitespace separates terms outside quotes.

```text
WHITESPACE  = " " | "\t" | "\r" | "\n"
BARE        = one or more non-whitespace characters
QUOTE       = '"'
PHRASE      = QUOTE { any character except QUOTE } QUOTE
NEGATE      = "-" | "NOT"
FIELD_NAME  = "ext" | "path" | "type" | "size" | "modified"
FIELD_TERM  = FIELD_NAME ":" (BARE | PHRASE)
```

`NOT` is a negation operator only when it appears as a standalone token before another term. Inside quoted phrases it is literal text.

## Syntax

```text
query       = term { WHITESPACE term }
term        = [ NEGATE WHITESPACE? ] primary
primary     = literal | phrase | field
literal     = BARE
phrase      = PHRASE
field       = FIELD_NAME ":" field_value
field_value = BARE | PHRASE
```

Adjacent positive terms are combined with implicit `AND`.

## Field Semantics

`ext:value`

- Matches the file extension without a leading dot.
- Matching is case-insensitive.
- `ext:` with an empty value is invalid.

`path:value`

- Matches normalized path text.
- Both `\` and `/` are normalized to `/`.
- Matching is case-insensitive.

`type:value`

- Accepted values: `file`, `folder`, `other`.
- `directory` is accepted as an alias for `folder`.

`size:value`

- Accepted values:
  - exact bytes: `size:1024`
  - comparison: `size:>1024`, `size:>=1024`, `size:<1024`, `size:<=1024`
  - inclusive range: `size:100..200`
- Sizes are base-10 byte counts in MVP.

`modified:value`

- Accepted values:
  - exact day: `modified:2026-07-03`
  - comparison: `modified:>2026-07-03`, `modified:>=2026-07-03`, `modified:<2026-07-03`, `modified:<=2026-07-03`
  - inclusive day range: `modified:2026-07-01..2026-07-03`
- Dates use `YYYY-MM-DD`.

## Normalization

- Text matching uses Unicode lowercase expansion through Rust standard-library character lowercase mapping.
- Path separators normalize to `/`.
- No diacritic folding is performed in MVP.
- No locale-specific casing rules are promised.

## Diagnostics

Diagnostics must include:

- source span start and end byte offsets;
- deterministic category;
- original wording owned by FFinder.

Required categories:

- empty query;
- query too long;
- too many tokens;
- unterminated quote;
- unknown field;
- empty field value;
- invalid field value;
- missing negated term.
