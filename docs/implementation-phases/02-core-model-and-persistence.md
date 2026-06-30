# Phase 02: Core Model and Persistence

Status: planned execution reference

## Purpose

Turn raw filesystem observations into stable project-owned identity, metadata, path graph, snapshot, and recovery rules.

## Primary Goal

Implement the core model and persistent snapshot system with deterministic WAL/checkpoint behavior, tombstones, dirty-volume state, and corruption recovery.

## Non-Goals

- Implementing the final query engine.
- Running as a production Windows service.
- Providing GUI or release packaging.
- Adding content indexing.

## Inputs and Dependencies

- Phase 01 validated filesystem identity observations.
- [`../13_decision_log.md`](../13_decision_log.md) persistence baseline.
- [`../06_testing_and_quality_strategy.md`](../06_testing_and_quality_strategy.md)
- [`../08_backlog_epics_tasks.md`](../08_backlog_epics_tasks.md) Epics 3 and 4.

## Deliverables

- `ItemId`, `VolumeId`, and `FileKey` model types.
- Item metadata columns for name, parent, kind, size, timestamps, attributes, and volume.
- Name table and volume table.
- Parent graph and path reconstruction.
- Snapshot manifest with schema version and generation.
- Segment formats for items, names, volumes, and metadata.
- WAL or update log with checkpoint rules.
- Last-known-good snapshot pointer.
- Tombstone representation.
- Dirty-volume state and rebuild trigger.

## Implementation Tasks

- Define stable internal IDs that do not expose raw OS buffers outside boundary crates.
- Model file identity across NTFS file references and future ReFS identifiers.
- Define item lifecycle states: active, tombstoned, dirty, and unknown.
- Implement parent graph updates and cycle rejection.
- Implement path reconstruction with bounded cache behavior.
- Define snapshot directory layout and manifest fields.
- Write segment serialization and validation.
- Publish snapshots atomically using a manifest pointer.
- Persist journal checkpoints only after the corresponding generation is durable.
- Implement last-known-good fallback for corrupt or partial snapshots.
- Add dirty-volume state when checkpoints cannot be trusted.
- Add tests for load, save, corrupt data, crash order, and schema mismatch.

## Security and Clean-Room Requirements

- Persist only project-owned data formats.
- Do not copy database layouts or recovery behavior from proprietary tools.
- Treat filenames and paths as sensitive local metadata in logs.
- Keep future ACL/security fingerprints optional and clearly documented.
- Validate all persisted lengths, versions, and offsets before use.

## Testing and Verification

- Unit tests for model invariants and path reconstruction.
- Roundtrip snapshot tests.
- Corrupt manifest and corrupt segment tests.
- Schema mismatch tests.
- Crash simulation around manifest publish and checkpoint persistence.
- Tombstone and dirty-volume tests.
- Migration test harness scaffold.
- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.

## Performance or Reliability Gates

- Snapshot load must avoid unnecessary full rescans when the manifest is valid.
- Corrupt snapshots must fail closed into last-known-good or rebuild state.
- Checkpoint persistence must never claim a journal position newer than the durable snapshot generation.
- Path cache growth must be bounded or measurable.

## Documentation Updates

- Document snapshot layout and recovery invariants.
- Add ADRs for persistence commit protocol and segment format.
- Update open questions if any model field cannot support future ReFS or ACL-aware mode.

## Acceptance Criteria

- A scan result can be saved and loaded without losing identity, parent, name, or metadata relationships.
- Corruption tests produce clear rebuild or fallback behavior.
- Checkpoint rules are documented and covered by crash-order tests.
- Tombstones and dirty-volume states are represented in the model.

## Exit Criteria

- Phase 03 can build indexes from loaded model data.
- Phase 05 can apply journal replay to the model without redesigning persistence.
- Persistence invariants are stable enough for CLI and service contracts.

## Risks and Mitigations

- Risk: model cannot support future filesystems. Mitigation: use an extensible `FileKey` design and keep raw OS identifiers abstract.
- Risk: crash recovery loses updates. Mitigation: generation-based manifest publication and tests for every write ordering.
- Risk: snapshots expose sensitive metadata. Mitigation: document storage locations and avoid verbose path logging.

## Handoff to Next Phase

Phase 03 receives stable in-memory model accessors, snapshot load APIs, item metadata columns, and path reconstruction APIs for indexing and query evaluation.
