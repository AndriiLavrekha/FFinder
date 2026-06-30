# Implementation Roadmap

Status: [Inference-heavy roadmap]

Detailed execution references for each phase live in [`implementation-phases/README.md`](implementation-phases/README.md). Keep this file as the high-level roadmap; use the phase files for concrete tasks, quality gates, acceptance criteria, dependencies, and handoff conditions.

## Phase 0 — Research hardening and clean-room setup

Goal: establish legal, technical, and repository boundaries.

Deliverables:

- Repository created with independent name.
- Product name: FFinder.
- Dual MIT/Apache-2.0 license files.
- `NOTICE` file stating no affiliation with Voidtools/Everything.
- Contribution policy.
- Security policy.
- Architecture decision record template.
- Public API/source research map.
- Clean-room rules.
- Unsafe-code policy.
- Phase 0 review, decision log, and open-question register.
- Initial Rust workspace.
- Windows CI baseline.

Exit criteria:

- Project builds empty workspace on Windows.
- Design docs exist in repo.
- Unsafe-code policy exists.
- No copied assets/docs/query examples from proprietary sources.
- MVP security mode, IPC baseline, persistence commit protocol, and reduced query grammar are accepted or explicitly blocked.
- CI runs `cargo fmt`, `cargo clippy`, and `cargo test` on Windows.

## Phase 1 — NTFS enumeration proof of concept

Goal: prove that the project can enumerate NTFS metadata through documented Windows APIs.

This phase may use an elevated CLI proof of concept. That CLI is disposable and must not become the production privilege model. Production clients remain unprivileged and communicate with the service after Phase 3.

Deliverables:

- Volume discovery.
- Volume handle opening.
- Filesystem type detection.
- USN journal query.
- Initial enumeration.
- USN record parser.
- Parent/name table.
- Path reconstruction prototype.
- CLI command: `indexer scan C:`.

Tests:

- Unit tests for record parsing.
- Integration test on temporary NTFS test volume where possible.
- Golden test for path reconstruction.
- Error tests for access denied/offline volume.

Exit criteria:

- Enumerates real system volume read-only.
- Counts files/folders.
- Reconstructs sample paths.
- Does not require GUI/admin session if service path is used.
- Windows API wrapper boundaries are reusable by the later service.

## Phase 2 — Persistent snapshot

Goal: save and reload an index quickly.

Deliverables:

- Snapshot manifest.
- Item/name/volume segment format.
- Schema version.
- Last-known-good snapshot.
- Load-time validation.
- CLI command: `indexer load-status`.

Tests:

- Roundtrip snapshot tests.
- Corrupt manifest tests.
- Schema mismatch tests.
- Crash simulation around manifest publish.

Exit criteria:

- Initial scan writes snapshot.
- Restart loads snapshot without full rescan.
- Corrupt snapshot leads to clear rebuild path.

## Phase 3 — USN replay and live updates

Goal: maintain index incrementally and introduce the minimal service harness needed for production privilege boundaries.

Deliverables:

- Minimal Windows service or service-like daemon harness.
- Named-pipe IPC skeleton with version negotiation and status request.
- Stored journal checkpoint.
- Replay from last USN.
- Live journal reader loop.
- Rename/move/delete/create handling.
- Dirty volume detection.
- Batch update pipeline.
- Index generation publishing.

Tests:

- Service start/stop smoke test.
- Named-pipe protocol version test.
- Create/delete/rename/move integration tests.
- Journal mismatch simulation.
- Service restart replay test.
- Rename directory with descendants test.
- High-change-rate stress test.

Exit criteria:

- Non-admin CLI can request status through the service.
- Files created while service is offline appear after replay.
- Files renamed while service is running update quickly.
- Journal mismatch triggers rebuild state.

## Phase 4 — Search engine MVP

Goal: query filename/path metadata fast.

Deliverables:

- Normalization pipeline.
- Trigram candidate index.
- Extension index.
- File/folder bitsets.
- Date/size filters.
- Boolean query AST.
- Query evaluator.
- Paging API.
- CLI search command.

Tests:

- Parser golden tests.
- Query evaluator tests.
- Unicode normalization tests.
- Wildcard tests.
- Regex prefilter tests, if included.
- Million-entry synthetic benchmark.

Exit criteria:

- CLI returns correct results for name/path/ext queries.
- Common queries are low-latency on synthetic large corpus.
- Stale/cancelled query handling works.

## Phase 5 — Windows service and IPC

Goal: harden the service and IPC contract for search, admin operations, and client authentication.

Deliverables:

- Production Windows service crate.
- Installer/development service registration script.
- Complete named-pipe IPC.
- Client authentication.
- Query request/response protocol.
- Status protocol.
- Cancellation support.
- Structured errors.

Tests:

- IPC protocol tests.
- Permission tests.
- Multi-client query tests.
- Service restart tests.
- Cancellation tests.

Exit criteria:

- CLI talks to running service.
- Service can start at boot.
- Normal user can query index.
- Admin-only work is isolated in service.
- Request limits, cancellation, stale-generation errors, and authorization failures are covered by contract tests.

## Phase 6 — GUI MVP

Goal: deliver a usable search window.

Deliverables:

- Search box.
- Virtualized result table.
- Columns: name, path, size, modified.
- Basic sorting.
- Open file.
- Open containing folder.
- Copy path.
- Settings for indexed volumes.
- Index status display.

Tests:

- GUI smoke tests where practical.
- IPC contract tests with fake service.
- UI latency manual benchmark.
- Keyboard navigation checks.

Exit criteria:

- User can install, index, type, find, and open files.
- Result table handles large result sets without loading every row into UI memory.

## Phase 7 — Folder indexing fallback

Goal: support non-NTFS folders and network shares with honest freshness reporting.

Deliverables:

- Recursive folder scanner.
- Watcher integration.
- Periodic reconciliation.
- Offline/stale state.
- Settings UI.
- CLI controls.

Tests:

- Local folder scan tests.
- File watcher tests.
- Offline path simulation.
- Network path behavior manual tests.

Exit criteria:

- User can add a folder root.
- Folder root appears in search.
- Stale/offline state is visible.

## Phase 8 — Packaging and open-source release

Goal: release a credible alpha.

Deliverables:

- GitHub Releases workflow.
- Windows MSI installer.
- Portable ZIP package.
- SHA-256 checksum generation.
- Release notes template.
- README.
- User guide.
- Admin guide.
- Security model doc.
- Troubleshooting guide.
- Benchmark results.
- Issue templates.
- Contribution guide.

Tests:

- Clean machine install test.
- Upgrade test.
- Uninstall test.
- Portable run test.
- Service permission test.
- Artifact checksum verification test.
- Release package contains `LICENSE`, `NOTICE`, and known-limitations docs.

Exit criteria:

- Public alpha can be installed and removed cleanly.
- Known limitations are explicit.
- Logs and diagnostics are useful.
- GitHub Release artifacts are manually reviewable before publishing.

## Phase 9 — V1 expansion

Goal: match expected power-user functionality.

Deliverables:

- ReFS support.
- Search history.
- Run history.
- Bookmarks/filters.
- More sort fields.
- Export/import file list.
- Shell context menu integration.
- Regex mode.
- Diacritic/case settings.

## Phase 10 — V2 expansion

Goal: surpass basic filename search.

Deliverables:

- Property indexing.
- Content indexing for selected folders.
- Duplicate detection.
- Local HTTP API.
- Remote API prototype.
- Sandboxed extractor workers.
- Plugin SDK experimental.
- ACL-aware query mode.
