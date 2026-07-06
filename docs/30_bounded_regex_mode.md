# Bounded Regex Mode

Status: Phase 10 query-engine foundation

Phase 10 adds a bounded regex predicate for filename/path metadata queries. This is an engine-level query feature, not content indexing and not a shell integration.

## Syntax

Use `regex:<pattern>` in the normal query string:

```powershell
ffinder search "regex:^report-[0-9]+\.txt$ type:file" --output json
```

Quoted patterns are supported when the pattern contains whitespace:

```powershell
ffinder search "regex:\"^quarterly report [0-9]+\\.pdf$\"" --output json
```

## Bounds

- Pattern length is capped at 128 bytes.
- Empty patterns are rejected.
- Invalid regex syntax is rejected during query parsing as `invalid_query`.
- Matching is case-insensitive and runs against normalized file name and path metadata.
- Evaluation checks the existing cancellation token during candidate filtering, so CLI timeout and Ctrl+C cancellation paths remain applicable.
- The first regression gate uses deterministic operation-count budgets on the synthetic corpora. It does not claim wall-clock latency or memory budgets yet.

## Current Limits

Regex mode currently applies only to filename/path metadata. It does not search file contents, Windows properties, alternate data streams, or ACL-filtered views. The evaluator uses Rust's regex engine and project-owned query limits; future work can add richer field-specific regex forms if alpha feedback justifies them.
