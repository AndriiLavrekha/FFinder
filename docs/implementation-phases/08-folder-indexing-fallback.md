# Phase 08: Folder Indexing Fallback

Status: MVP contract complete; production watcher/scheduler hosting and live hardware/share validation deferred to release/service lifecycle work

## Purpose

Support useful indexing for non-NTFS locations, removable paths, and network shares while being honest about freshness.

## Primary Goal

Add a folder indexing fallback with recursive scan, watch, reconcile, stale/offline state, include/exclude rules, and clear CLI/GUI controls.

## Non-Goals

- Treating folder indexing as equally fresh as USN-backed NTFS indexing.
- Enterprise remote indexing.
- Content indexing.
- Syncing data between machines.

## Inputs and Dependencies

- Phase 02 model and persistence.
- Phase 03 search indexes.
- Phase 04 IPC contracts.
- Phase 06 CLI controls.
- Phase 07 GUI settings and diagnostics.
- [`../08_backlog_epics_tasks.md`](../08_backlog_epics_tasks.md) Epic 11.

## Deliverables

- [x] Folder root configuration model.
- [x] Folder root configuration persistence text model.
- [x] Recursive folder scanner.
- [x] Watcher integration for supported locations. Current checkpoints implement service-side watcher event intake over IPC, a deterministic daemon-side poll/dispatch runtime boundary, a Windows `ReadDirectoryChangesW` adapter boundary, and a bounded injectable service-host tick hook; default nonblocking service-mode watcher startup is deferred.
- [x] Periodic reconciliation. Current checkpoints implement the forced service reconciliation action, a deterministic daemon-side scheduler boundary, and a bounded injectable service-host tick hook; default autonomous scheduler startup is deferred.
- [x] Include and exclude rules.
- [x] Offline and stale states.
- [x] CLI commands for adding, listing, removing, and rebuilding folder roots. Current checkpoint lists service-reported roots, supports service-backed add/remove IPC mutations with an optional file-backed config path, and supports explicit `folders rebuild <id> --force` rescan into the service search generation.
- [x] GUI settings and status for folder roots.
- [x] Source-aware search rows for folder-root identity.

## Implementation Tasks

- Define folder root identity and persistence fields. Current implementation includes a dependency-free `ffinder-folder-roots-v1` text store with duplicate-id rejection and remove/list semantics.
- Implement recursive scanning with bounded memory and cancellation.
- Add include/exclude rule parsing and validation.
- Convert scanned entries into the same core model shape used by search.
- Integrate filesystem watcher events where reliable. Current implementation provides the service IPC intake contract, stale/offline state transitions, a bounded daemon-side watcher poll/dispatch boundary, a Windows `ReadDirectoryChangesW` adapter boundary, and a service-host tick hook for injected runtimes.
- Add periodic reconciliation for missed events. Current implementation provides the forced service reconciliation action that rescans a configured root and replaces that root's indexed rows, plus a deterministic scheduler boundary with fake-time due-root selection, per-tick limits, and service-host tick integration for injected schedulers.
- Detect offline roots and mark state visible to clients.
- Mark stale roots when watcher guarantees are insufficient.
- Add CLI controls for root management and rebuild. Current implementation covers list/add/remove/rebuild over negotiated IPC with file-backed service-core config support.
- Add GUI settings for root management and status.
- Ensure search results can identify their source volume or folder root.

## Security and Clean-Room Requirements

- Respect user-configured include and exclude rules before indexing metadata.
- Do not claim real-time freshness for watcher-backed or scan-backed roots.
- Avoid indexing hidden/system areas outside configured roots.
- Treat network paths as sensitive and avoid verbose path logs.
- Keep examples original and avoid copying another product's include/exclude syntax.

## Testing and Verification

- Local folder scan tests.
- Include/exclude rule tests.
- Watcher event tests where platform support is reliable. Current service-core tests cover watcher event intake; daemon tests cover deterministic poll/dispatch into `ServiceCore`, safe notification-buffer parsing, and watcher config validation; service-host tests cover injected watcher ticks before named-pipe request handling; live `ReadDirectoryChangesW` smoke remains ignored/manual.
- Reconciliation tests for missed changes. Current service-core tests cover reconciliation recovering a missed file into search, daemon tests cover bounded scheduler dispatch through `ServiceCore`, and service-host tests cover injected scheduler ticks before named-pipe request handling.
- Offline path simulation.
- Network path manual behavior checks remain release validation.
- CLI and GUI fake-state tests for stale and offline roots.
- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.

## Performance or Reliability Gates

- Recursive scans must be cancellable.
- Reconciliation must avoid unbounded CPU or IO loops.
- Offline roots must not block service startup.
- Search must indicate stale or offline source state when relevant.

## Documentation Updates

- [x] Document differences between NTFS journal indexing and folder fallback indexing.
- [x] Add include/exclude rule reference.
- [x] Add pre-alpha troubleshooting notes for network shares and removable drives. Live share/removable hardware checks remain release validation.

## Acceptance Criteria

- User can add a folder root and find files from that root in search.
- Offline and stale states are visible through CLI and GUI.
- Include and exclude rules affect indexing predictably.
- Reconciliation can recover from missed watcher events through the forced service reconciliation action, and a deterministic scheduler boundary can dispatch due roots through the service. A bounded service-host tick hook can host injected scheduler ticks; default autonomous scheduler startup remains deferred.

## Exit Criteria

- Public alpha can support non-NTFS roots with honest limitations.
- Phase 09 can document folder fallback behavior in user and troubleshooting guides.

## Risks and Mitigations

- Risk: users assume folder roots are as fresh as NTFS volumes. Mitigation: explicit stale/offline UX and docs.
- Risk: network scans are expensive. Mitigation: throttling, cancellation, and clear manual checks.
- Risk: include/exclude rules are ambiguous. Mitigation: rule tests and exact documentation.

## Handoff to Next Phase

Phase 09 receives a complete MVP feature set with known limitations ready for packaging, release notes, and install validation.
