# Phase 05: Journal Replay and Live Updates

Status: in progress; replay-core, safe journal-read boundary, and persisted replay publication implemented

## Purpose

Keep the index fresh after the initial scan by applying USN journal updates and detecting conditions that require rebuild.

## Primary Goal

Harden USN replay, live updates, restart catch-up, journal mismatch handling, rename/move/delete behavior, and crash-order tests.

## Non-Goals

- Adding non-NTFS folder indexing.
- Building GUI features.
- Publishing release artifacts.
- Implementing content indexing.

## Inputs and Dependencies

- Phase 01 Windows filesystem API findings.
- Phase 02 persistence and checkpoint rules.
- Phase 04 service lifecycle and IPC status contracts.
- [`../08_backlog_epics_tasks.md`](../08_backlog_epics_tasks.md) Epic 5.

## Deliverables

- Stored journal checkpoint per indexed volume.
- Replay planning from last durable USN.
- Pure replay-core application for create, delete, rename, move, attribute, size, and timestamp update handling.
- Safe owned `FSCTL_READ_USN_JOURNAL` batch reader.
- Live journal reader loop hosted by the service.
- Directory descendant update strategy for moves and renames.
- Journal mismatch detection.
- Dirty-volume and rebuild-required states.
- Batch apply pipeline and generation publication.
- Restart catch-up behavior.

## Implementation Tasks

- Load volume checkpoints only after validating the durable snapshot generation.
- Query current journal metadata and compare with stored identifiers.
- Replay records from the stored checkpoint to current position.
- Apply create and metadata update records to active items.
- Apply delete records as tombstones.
- Pair or reconcile rename old/new name records.
- Handle moves by updating parent references and invalidating affected path cache entries.
- Detect missing or truncated journal ranges and mark the volume dirty.
- Batch updates into generation publications with clear ordering.
- Resume replay after service restart without losing or double-applying records.
- Surface volume freshness, dirty state, and rebuild requirements through status IPC.

## Implemented Checkpoints

- Pure `core-model` replay start decisions compare stored checkpoints with current journal metadata and return replay, up-to-date, or dirty-volume decisions.
- Pure `core-model` replay batches apply create, delete, rename, move, size, timestamp, and attribute records to `MutableSnapshotModel`.
- Replay application is restart-idempotent when the model already carries the target checkpoint.
- IPC status responses now include structured per-volume freshness and dirty reasons while preserving the simple `volumes` list.
- `index-store` exposes replay checkpoint publication that refuses to publish checkpoints ahead of the durable snapshot generation.
- `winfs-usn` exposes a safe owned `FSCTL_READ_USN_JOURNAL` batch API, bounded collection helper, response parser, and replay-relevant reason-bit classifier.
- `core-model` exposes an injectable replay cycle that returns dirty, up-to-date, or applied outcomes and only fetches journal batches after checkpoint/current-journal validation.
- `index-store` exposes a persisted replay publication boundary that decodes current snapshot segments, applies replay through `MutableSnapshotModel`, publishes the replayed current generation, and advances the replay checkpoint only after the target generation is durable. Up-to-date replay publishes only the checkpoint without rewriting the existing generation.
- `index-store` can publish dirty-volume state directly from a replay-cycle dirty outcome while leaving up-to-date and applied outcomes as no-ops for the dirty-state file.

## Deferred Phase 05 Work

- Long-running service-hosted live journal reader loop using the safe `winfs-usn` batch API.
- Service-hosted restart catch-up orchestration around the persisted replay publication helper.
- Directory descendant path-cache invalidation beyond direct parent-key updates.
- High-change-rate stress tests over the live reader.
- Service-hosted dirty-volume status refresh after persisted dirty-state publication.

## Security and Clean-Room Requirements

- Continue using documented Windows APIs only.
- Keep unsafe parsing inside boundary crates.
- Avoid logging user paths during high-volume replay except under explicit diagnostic settings.
- Do not claim ACL-aware freshness or filtering.
- Treat journal mismatch as a correctness condition, not a recoverable detail hidden from users.

## Testing and Verification

- Integration tests for create, delete, rename, move, size, timestamp, and attribute updates.
- Service restart replay test.
- Journal mismatch simulation.
- Rename directory with descendants test.
- Crash-order tests around checkpoint and generation publication.
- High-change-rate stress test.
- Dirty-volume status contract test.
- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.

## Performance or Reliability Gates

- Replay must be idempotent across service restarts.
- Batch publication must not expose partially applied generations.
- High-change-rate workloads must preserve bounded memory growth.
- Journal mismatch must force rebuild state instead of silently serving stale data.

## Documentation Updates

- Document replay ordering and checkpoint invariants.
- Update troubleshooting docs for rebuild-required and dirty-volume states.
- Record any unresolved filesystem-specific behavior in open questions.

## Acceptance Criteria

- Files created while the service is offline appear after replay.
- Files renamed while the service is running update promptly.
- Deletes become tombstones and disappear from normal search results.
- Journal mismatch triggers visible rebuild state.
- Crash-order tests prove checkpoints do not outrun durable generations.

## Exit Criteria

- The service can maintain a fresh NTFS index for normal create, rename, move, delete, and metadata changes.
- CLI and GUI clients can rely on status fields that describe freshness and rebuild needs.

## Risks and Mitigations

- Risk: rename pairing edge cases corrupt paths. Mitigation: reconstruction tests and conservative dirty-state fallback.
- Risk: checkpoint writes create false freshness. Mitigation: checkpoint only after durable generation publication.
- Risk: high churn overwhelms clients. Mitigation: batch updates and expose generation-based paging.

## Handoff to Next Phase

Phase 06 receives service status, search, rebuild, volume, and freshness contracts that can be exposed through scriptable CLI commands.
