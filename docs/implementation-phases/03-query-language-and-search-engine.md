# Phase 03: Query Language and Search Engine

Status: planned execution reference

## Purpose

Make loaded filename and path metadata searchable with predictable MVP query semantics.

## Primary Goal

Implement the reduced MVP query grammar, parser diagnostics, candidate generation, name/path indexes, paging, cancellation, and benchmark corpus.

## Non-Goals

- Content or property indexing.
- Regex by default.
- Public compatibility claims with another product's query language.
- GUI-specific behavior.
- Remote API behavior.

## Inputs and Dependencies

- Phase 02 core model and persistence.
- [`../13_decision_log.md`](../13_decision_log.md) MVP query scope.
- [`../06_testing_and_quality_strategy.md`](../06_testing_and_quality_strategy.md)
- [`../08_backlog_epics_tasks.md`](../08_backlog_epics_tasks.md) Epics 6 and 7.
- [`03-mvp-query-grammar.md`](03-mvp-query-grammar.md) formal MVP grammar.
- [`03-benchmark-baseline.md`](03-benchmark-baseline.md) synthetic benchmark baseline.

## Deliverables

- Formal reduced MVP grammar.
- Lexer, parser, AST, and diagnostics.
- Query fields: literals, quoted phrases, implicit AND, unary NOT, `ext:`, `path:`, `type:`, `size:`, and `modified:`.
- Normalization pipeline for names and paths.
- Trigram or equivalent candidate index.
- Extension index.
- File/folder bitsets.
- Date and size filtering.
- Candidate generation and bitset composition.
- Paging API and generation-aware cancellation.
- Synthetic benchmark corpus.

## Implementation Tasks

- Write the grammar in project docs before coding parser behavior.
- Implement lexer tokens for literals, quotes, fields, operators, and ranges.
- Implement parser diagnostics with source spans and user-facing error categories.
- Normalize case, separators, and Unicode according to documented MVP rules.
- Build name and path candidate indexes from Phase 02 model data.
- Build extension, type, size, and modified filters.
- Compose query predicates with implicit AND and unary NOT.
- Return paged results with stable generation identifiers.
- Add cancellation checks to parsing, planning, and evaluation where needed.
- Add benchmark fixtures for small, medium, and large synthetic corpora.
- Keep regex, OR grouping, content fields, and ranking history outside MVP code paths.

## Security and Clean-Room Requirements

- Use original query examples and diagnostics.
- Do not claim syntax compatibility with proprietary search tools.
- Bound query length, token count, wildcard expansion, and evaluation time.
- Ensure cancellation can stop expensive queries.
- Treat search results as local metadata and avoid logging full result sets by default.

## Testing and Verification

- Parser golden tests for accepted and rejected queries.
- Query evaluator tests for literals, phrases, fields, negation, ranges, and paging.
- Unicode normalization tests.
- Candidate generation tests that compare indexed results with a simple reference evaluator.
- Cancellation tests for long-running synthetic queries.
- Benchmark run on the synthetic corpus with recorded machine and corpus details.
- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.

## Performance or Reliability Gates

- Common name and extension queries must avoid full scans on large corpora after indexes are built.
- Query evaluation must return bounded pages and avoid materializing every result in client memory.
- Cancellation must have a documented maximum observation interval under benchmark load.
- Diagnostics must be deterministic for invalid input.

## Documentation Updates

- Document MVP grammar and examples in original wording.
- Record benchmark methodology and baseline results.
- Update open questions for any deferred query semantics.

## Acceptance Criteria

- CLI or test harness queries return correct results for name, path, extension, type, size, and modified filters.
- Parser diagnostics identify invalid syntax without panics.
- Paging and cancellation behavior are tested.
- Benchmark data exists for the MVP query engine.

## Exit Criteria

- Phase 04 can expose query and status contracts around stable request and response types.
- Phase 06 can build scriptable CLI search behavior on the query API.
- Phase 07 can build a virtualized result table without loading full result sets.

## Risks and Mitigations

- Risk: query syntax grows before limits exist. Mitigation: enforce MVP grammar and defer regex or OR grouping.
- Risk: index memory exceeds expectations. Mitigation: benchmark corpus and memory measurements before expanding features.
- Risk: diagnostics copy another product's phrasing. Mitigation: write original examples and messages.

## Handoff to Next Phase

Phase 04 receives query request, response, paging, cancellation, and error types that can be serialized over named-pipe IPC.
