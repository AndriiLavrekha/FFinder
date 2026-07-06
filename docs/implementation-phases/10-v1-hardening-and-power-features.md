# Phase 10: V1 Hardening and Power Features

Status: implemented with documented deferrals; user-profile foundation, default profile path policy, explicit profile/file-list CLI utilities, GUI profile controls, read-only diagnostics collection, read-only repair-plan scaffolding, diagnostics bundle with explicit log inclusion, deterministic V1 regression gates, local alpha issue triage scaffolding, bounded regex query-engine support, and ReFS capability classification are implemented.

## Purpose

Convert the alpha-quality MVP into a dependable V1 for power users.

## Primary Goal

Harden reliability, diagnostics, and performance while adding selected power features such as ReFS, history, bookmarks, shell actions, export/import, and bounded regex mode.

## Non-Goals

- Content and property indexing.
- Enterprise ACL-aware mode.
- Remote search.
- Plugin SDK.
- Major UI rewrite without evidence.

## Inputs and Dependencies

- Phase 09 public alpha data and issue reports.
- [`../08_backlog_epics_tasks.md`](../08_backlog_epics_tasks.md) Epic 14.
- Benchmark results and support diagnostics from MVP usage.
- Open questions resolved by alpha feedback.

## Deliverables

- Local user-profile data boundary for optional history, saved filters, bookmarks, and file-list export/import.
- ReFS support where documented APIs and identity model support it. Current implementation classifies ReFS USN-capable volumes as 128-bit identity candidates; live ReFS enumeration remains deferred.
- Search and run history.
- Bookmarks or saved filters.
- More sort fields.
- Export/import file list.
- Shell context menu integration if security review accepts it.
- Regex mode only with limits, cancellation, and benchmarks. Current implementation supports bounded filename/path regex predicates in the query engine.
- Broader diagnostics and repair commands. Current implementation includes read-only collection, read-only repair-plan output, and a manifest/service-state bundle with explicit caller-provided log inclusion; mutating repair commands remain deferred.
- Performance and reliability regression suite. Current implementation includes a local deterministic V1 regression suite over query operation-count gates, regex operation-count gates, and profile/file-list format roundtrips; latency and memory baselines remain deferred.

## Implementation Tasks

- Add project-owned local user-profile format and tests for history, saved filters, bookmarks, and file-list export/import.
- Triage alpha issues into correctness, performance, UX, packaging, and feature categories. Current implementation provides a local CLI/library scaffold; real issue ingestion and alpha regression-test follow-up remain manual.
- Define V1 performance budgets from measured MVP data. Current deterministic operation-count budgets are implemented; measured hardware latency and memory budgets remain deferred until representative alpha data exists.
- Add ReFS support behind filesystem capability checks. Current implementation classifies NTFS/ReFS USN identity capabilities and rejects ReFS without the documented USN support flag before journal work.
- Add history storage with privacy controls.
- Add bookmarks or saved filters using project-owned formats.
- Add shell actions with explicit user consent and service authorization.
- Add export/import file list support with schema versioning.
- Add regex mode with query limits, timeout, cancellation, and benchmark gates. Current query-engine slice caps patterns at 128 bytes, validates syntax during parsing, uses existing cancellation checks, and adds deterministic operation-count gates.
- Expand diagnostics for index corruption, stale roots, service health, and IPC errors. Current repair-plan output is read-only and bundles can include explicit local log files, capped at 1 MiB each, but do not discover logs automatically.
- Add regression tests for alpha-reported failures. Current implementation provides the deterministic suite scaffold; issue-specific regression tests remain manual until real alpha issues are selected.

## Security and Clean-Room Requirements

- Do not add shell integration without explicit security review.
- Make history and bookmarks optional or clear to users.
- Keep regex resource limits strict.
- Keep ReFS implementation based on documented APIs.
- Avoid copying feature names, examples, or UI patterns from proprietary tools.

## Testing and Verification

- Regression tests for alpha-reported bugs. Current alpha triage scaffolding classifies and counts issues; each real bug still needs a focused regression test before it is considered resolved.
- ReFS tests or documented manual verification on suitable volumes.
- History and bookmark persistence tests.
- Shell action permission tests where included.
- Regex parser, evaluator, cancellation, and benchmark tests.
- Export/import schema tests.
- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.

## Performance or Reliability Gates

- V1 must meet documented query latency and startup budgets on benchmark corpora. Current gates enforce deterministic operation-count budgets; measured latency/startup gates remain deferred until a named hardware baseline exists.
- Regex mode must fail safely when limits are exceeded.
- Diagnostics must identify the failing subsystem in common support cases.
- Upgrade from alpha data must preserve or rebuild indexes predictably.

## Documentation Updates

- Add V1 power-feature foundation docs for local profile privacy and file-list export/import formats.
- Update user guide for history, bookmarks, regex, shell actions, and export/import.
- Update security docs for shell integration and local history storage.
- Publish benchmark methodology and V1 results.
- Update known limitations.

## Acceptance Criteria

- High-priority alpha correctness and reliability issues are resolved or documented with rationale.
- V1 power features are covered by tests and docs.
- Regex mode is bounded and cancellable.
- Diagnostics reduce support ambiguity for common failures.

## Exit Criteria

- V1 release candidate can be packaged with clear portable-package behavior and stable user-facing local features. MSI upgrade behavior remains deferred by user decision until a production service executable and installer project exist.
- V2 research can begin without destabilizing the V1 maintenance path.

## Risks and Mitigations

- Risk: power features dilute correctness work. Mitigation: alpha issue triage gates feature selection.
- Risk: regex causes performance cliffs. Mitigation: explicit limits, cancellation, and benchmark enforcement.
- Risk: shell integration increases attack surface. Mitigation: security review and opt-in installation.

## Handoff to Next Phase

Phase 11 receives a stable V1 baseline, measured performance data, and clear boundaries for advanced and enterprise experiments.
