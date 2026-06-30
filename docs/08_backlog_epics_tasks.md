# Backlog, Epics, and Tasks

Status: [Inference-heavy project backlog]

## Epic 1 — Repository and governance

### Deliverables

- Rust workspace.
- License.
- NOTICE.
- CONTRIBUTING.
- SECURITY.
- Architecture docs.
- CI baseline.
- ADR template.
- Clean-room policy.
- Unsafe-code policy.

### Tasks

- Choose independent project name.
- Create repository structure.
- Add workspace crates.
- Add formatter/linter setup.
- Add Windows CI job.
- Add issue templates.
- Add ADR template.
- Add clean-room contribution rule.
- Add unsafe-code policy.
- Add root README.

## Epic 2 — Windows filesystem API layer

### Deliverables

- Safe wrapper around volume and USN APIs.
- Record parser.
- Volume discovery.

### Tasks

- Implement volume enumeration.
- Implement volume handle opening.
- Implement filesystem type query.
- Implement USN journal query.
- Implement initial enumeration call.
- Parse USN record V2.
- Parse USN record V3.
- Prepare model for V4/128-bit IDs.
- Add parser tests.
- Add error mapping.

## Epic 3 — Core model

### Deliverables

- Stable internal data model.
- File/volume identity model.
- Path graph model.

### Tasks

- Define `ItemId`.
- Define `VolumeId`.
- Define `FileKey` enum.
- Define item metadata columns.
- Define name table.
- Define volume table.
- Implement parent graph.
- Implement path reconstruction.
- Implement path cache.
- Add rename/move tests.

## Epic 4 — Snapshot store

### Deliverables

- Persistent index store.
- Snapshot load/save.
- Recovery behavior.

### Tasks

- Define snapshot manifest.
- Define schema version.
- Write item segment format.
- Write name segment format.
- Write volume metadata format.
- Implement atomic publish.
- Implement last-known-good pointer.
- Implement load validation.
- Add corruption tests.
- Add migration test harness.

## Epic 5 — Journal replay

### Deliverables

- Incremental update pipeline.
- Live change application.

### Tasks

- Store journal checkpoint.
- Implement read-journal loop.
- Handle create.
- Handle delete.
- Handle rename old/new name records.
- Handle move.
- Handle attribute update.
- Handle timestamp/size update.
- Detect journal mismatch.
- Add batch apply pipeline.
- Publish new index generations.
- Add replay integration tests.

## Epic 6 — Name/path search index

### Deliverables

- In-memory fast search index.
- Query evaluator.

### Tasks

- Implement string normalization.
- Implement trigram extraction.
- Build trigram-to-item map.
- Build extension index.
- Build file/folder bitsets.
- Build size/date indexes.
- Implement candidate generation.
- Implement bitset composition.
- Add benchmark corpus.
- Add query latency benchmarks.

## Epic 7 — Query language

### Deliverables

- Parser.
- AST.
- Diagnostics.

### Tasks

- Write formal grammar.
- Implement lexer.
- Implement parser.
- Implement quoted strings.
- Implement boolean operators.
- Implement field queries.
- Implement size/date parser.
- Implement wildcard parser.
- Add regex mode.
- Add parser golden tests.
- Add fuzz target.

## Epic 8 — Service and IPC

### Deliverables

- Windows service.
- Named pipe protocol.
- CLI client integration.

### Tasks

- Implement service lifecycle.
- Implement service configuration.
- Implement named pipe server.
- Define protocol messages.
- Implement query request.
- Implement status request.
- Implement cancellation.
- Implement error responses.
- Add IPC tests.
- Add multi-client tests.

## Epic 9 — CLI

### Deliverables

- Scriptable CLI.

### Tasks

- Add `search` command.
- Add `status` command.
- Add `volumes` command.
- Add `rebuild` command.
- Add JSON output.
- Add CSV output.
- Add path-only output.
- Add exit codes.
- Add CLI integration tests.

## Epic 10 — GUI MVP

### Deliverables

- Basic desktop search application.

### Tasks

- Choose UI toolkit.
- Implement IPC client.
- Build search box.
- Build virtualized result table.
- Add columns.
- Add sorting.
- Add open file action.
- Add open containing folder.
- Add copy path.
- Add settings window.
- Add index status window.
- Add keyboard navigation.

## Epic 11 — Folder indexing

### Deliverables

- Non-NTFS fallback indexing.

### Tasks

- Implement recursive scanner.
- Implement watcher integration.
- Implement reconciliation schedule.
- Add stale/offline state.
- Add include/exclude rules.
- Add folder settings UI.
- Add network path tests.

## Epic 12 — Packaging

### Deliverables

- Installable and portable release.

### Tasks

- Create installer.
- Register service.
- Add service uninstall.
- Add portable ZIP mode.
- Add config location strategy.
- Add release workflow.
- Add checksums.
- Write installation docs.
- Write troubleshooting docs.

## Epic 13 — Security hardening

### Deliverables

- Security model implementation.

### Tasks

- Named pipe ACL review.
- Client identity capture.
- Request size limits.
- Audit log.
- Optional ACL filtering prototype.
- Remote API threat model.
- Content extractor threat model.
- Security test suite.

## Epic 14 — V1 power features

### Deliverables

- Power-user feature set.

### Tasks

- ReFS support.
- Search history.
- Run history.
- Bookmarks.
- Filters.
- Regex mode.
- Diacritic settings.
- File list export/import.
- Shell context menu.

## Epic 15 — V2 advanced features

### Deliverables

- Beyond-filename search.

### Tasks

- Property extraction service.
- Content index service.
- Sandboxed workers.
- Duplicate detection.
- Hashing queue.
- Local HTTP API.
- Remote agent prototype.
- Plugin SDK draft.
