# Phase 0 Review

Status: implementation-readiness baseline

This review converts the design-pack risks into concrete gates that must be resolved before implementation begins. The goal is not to expand scope; it is to reduce ambiguity in the MVP.

## Critical Findings and Mitigations

### 1. MVP metadata visibility

Risk: A privileged indexer can discover filenames and paths that a normal user may not be allowed to see.

Mitigation: MVP uses **explicit local system-wide metadata mode**. It may return indexed names and paths without ACL filtering, but setup and first-run UI must warn that this mode is intended for trusted single-user or developer machines. Personal-only and ACL-aware modes remain design targets, not MVP claims.

Implementation gate: schema, IPC, and UI must still reserve room for future ACL filtering by storing optional security descriptor fingerprints and client identity metadata.

### 2. Roadmap sequencing

Risk: The previous roadmap placed offline replay and CLI search before the service/IPC boundary was established.

Mitigation: Phase 1 may use an elevated CLI only as a disposable NTFS proof of concept. Phase 2 introduces the core model and persistence. Phase 3 introduces the minimal Windows service harness and named-pipe IPC before claiming non-admin client access, offline replay, or GUI behavior.

### 3. Data model edge cases

Risk: A simple item-parent-name model is insufficient for hard links, reparse points, mounted folders, tombstones, journal gaps, removable volumes, and later ReFS 128-bit identifiers.

Mitigation: define the core identity model before storage code:

- `FileKey` supports `Ntfs64(u64)` and `Refs128(u128)`.
- `ItemId` is internal and never serialized as an external identity.
- Hard links are represented as separate path entries referencing the same `FileKey`.
- Reparse points are indexed as entries with `reparse_tag` and no default traversal.
- Deleted records become tombstones until a snapshot compaction phase.
- Journal gaps mark the affected volume dirty and block incremental replay until rebuild.

### 4. Snapshot and checkpoint ordering

Risk: persisting `next_usn` before the corresponding snapshot is durable can lose updates after a crash.

Mitigation: use a generation-based commit protocol:

1. Append update batch to WAL with `start_usn`, `end_usn`, and checksum.
2. Apply batch to mutable generation.
3. Write new snapshot directory and validate manifest.
4. Atomically publish manifest pointer for generation `N`.
5. Persist journal checkpoint `next_usn = end_usn + 1` only after manifest publish succeeds.
6. On startup, replay WAL entries newer than the published checkpoint or rebuild if validation fails.

### 5. Search engine proof points

Risk: trigram search, global sorting, regex, and very-short queries can dominate memory and latency.

Mitigation: MVP supports substring search with measured benchmarks and a fallback scan path for one- and two-character queries. Regex, advanced ranking, and expensive global sorts are gated behind explicit limits and benchmarks.

### 6. Query language scope

Risk: a broad query language increases parser ambiguity and clean-room risk.

Mitigation: MVP query grammar includes literals, quoted phrases, implicit AND, unary NOT, `ext:`, `path:`, `type:`, `size:`, and `modified:`. Regex, OR grouping, bookmarks, history-aware ranking, and content/property fields are deferred unless explicitly accepted later.

### 7. IPC contract

Risk: GUI, CLI, and service implementation will diverge without a concrete IPC baseline.

Mitigation: MVP uses Windows named pipes with an explicit security descriptor, version negotiation, bounded request sizes, cancellable query IDs, paged results, generation IDs, and structured error codes. HTTP API is not part of MVP.

## Pre-Implementation Gates

- Product name selected and checked for confusion risk.
- License selected.
- MVP security mode acknowledged.
- Minimal query grammar accepted.
- Data model edge cases documented in code-facing design.
- Snapshot/checkpoint commit protocol accepted.
- IPC transport and serialization selected.
- Windows CI and integration-test strategy approved.

Resolved project defaults:

- Product name: FFinder.
- License: dual MIT/Apache-2.0.
- MVP GUI toolkit: `egui`/`eframe`.
- Distribution: GitHub repository plus GitHub Releases.
- Release artifacts: portable ZIP, MSI installer, SHA-256 checksums, release notes, and source-build instructions.

## Implementation Rule

If a phase cannot pass its stated acceptance criteria, do not move forward by widening scope. Tighten the phase, add tests, or explicitly record a decision in `docs/13_decision_log.md`.
