# Testing and Quality Strategy

Status: [Inference-heavy test plan]

## Test philosophy

This project should be tested like infrastructure software, not like a small desktop widget. The core risks are data correctness, crash recovery, filesystem edge cases, privilege boundaries, performance regressions, and migration safety.

## Test layers

```mermaid
flowchart TB
    Unit[Unit Tests]
    Parser[Parser Golden Tests]
    Model[Model/Property Tests]
    FS[Filesystem Integration Tests]
    Service[Service/IPC Tests]
    E2E[End-to-End Tests]
    Perf[Performance Benchmarks]
    Security[Security Tests]
    Fuzz[Fuzz Tests]
    Migration[Migration Tests]

    Unit --> E2E
    Parser --> E2E
    Model --> E2E
    FS --> E2E
    Service --> E2E
    Perf --> ReleaseGate[Release Gate]
    Security --> ReleaseGate
    Migration --> ReleaseGate
    Fuzz --> ReleaseGate
```

## Unit tests

Areas:

- USN record parsing.
- File ID representation.
- Volume ID model.
- Path reconstruction.
- Name normalization.
- Extension extraction.
- Query parser.
- AST evaluation.
- Bitset operations.
- Date/size parser.
- Snapshot manifest validation.
- Error mapping.

## Parser golden tests

Each query feature needs positive and negative examples.

Examples:

- `report`
- `report draft`
- `report|draft`
- `!draft`
- `"annual report"`
- `ext:rs`
- `path:src`
- `size:>10mb`
- `modified:today`
- `type:folder`
- `regex:^build.*\.log$`

For each:

- Expected AST.
- Expected normalized terms.
- Expected diagnostics.
- Expected error location for invalid input.

## Model/property tests

Use property-based tests for:

- Path reconstruction invariants.
- Rename/move sequences.
- Create/delete/recreate sequences.
- Parent-child graph consistency.
- Snapshot roundtrip consistency.
- Query AST serialization.

## Filesystem integration tests

Run on Windows CI and local developer machines.

Test cases:

- Create file.
- Delete file.
- Rename file.
- Move file.
- Rename directory with descendants.
- Create hard link.
- Create symlink.
- Create junction.
- Create hidden/system file where possible.
- Change attributes.
- Change timestamps.
- Create Unicode filenames.
- Create very long paths.
- Create many files quickly.
- Restart service and replay changes.

## USN/journal tests

Test cases:

- Fresh volume scan.
- Replay from checkpoint.
- Replay after service stop/start.
- Journal ID mismatch simulation.
- Journal unavailable behavior.
- Access denied behavior.
- Buffer boundary parsing.
- Mixed record versions where possible.

## Folder index tests

Test cases:

- Recursive scan.
- Nested rename.
- Watcher event handling.
- Periodic reconciliation.
- Offline path state.
- Permission-denied folder.
- Large folder tree.
- File replaced atomically.

## IPC/service tests

Test cases:

- Client can connect.
- Protocol version negotiation succeeds for supported versions.
- Unsupported protocol version returns a structured error.
- Unauthorized client denied where policy applies.
- Multiple concurrent clients.
- Bounded concurrent local-pipe serving uses finite production limits of 64 active connections and 128 queued dispatch requests; zero limits are rejected.
- Capacity exhaustion returns the framed `IpcErrorCode::Overloaded` response (`"service is temporarily at capacity"`) rather than silently dropping a decoded request.
- Slow partial-frame clients cannot block unrelated admitted clients; malformed and oversized frames release their worker capacity.
- Cancellation while other requests are queued, denied shutdown while clients remain active, and authorized shutdown racing a new connection preserve their existing outcomes and join all owned workers.
- Concurrent response delivery ends after the stop-aware framed `WriteFile` completion and owned-handle close; it does not call `FlushFileBuffers` or wait for an unread client.
- The local-only pipe ACL, identity capture, request/frame limits, and remote-client rejection remain unchanged under concurrent load.
- Query cancellation.
- Generation-aware paging.
- Stale generation request returns a structured retryable error.
- Request larger than the configured limit is rejected.
- Admin command authorization is separate from search authorization.
- Service restart.
- Protocol version mismatch.
- Structured error mapping.
- Large response paging.

## GUI tests

Automated GUI testing can be limited at first. The main value is contract testing with a fake IPC service.

Test cases:

- Search box sends cancellable requests.
- Result table virtualizes rows.
- Sort changes request new result order.
- Open/copy actions call correct command.
- Settings UI serializes valid config.
- Error messages are visible.

Manual release checklist:

- Install.
- First run.
- Index start.
- Search common file.
- Open result.
- Rename file externally.
- Confirm search update.
- Stop service.
- Create file.
- Start service.
- Confirm replay.
- Uninstall.

## Performance benchmarks

Benchmark datasets:

- 100k items.
- 1M items.
- 5M items.
- 10M synthetic items.
- Real developer workstation corpus.
- Real build artifacts corpus.

Metrics:

- Initial scan time.
- Snapshot load time.
- Memory usage after load.
- Query p50/p95/p99 latency.
- Time to first page.
- Sort latency by field.
- Journal update apply latency.
- UI result render latency.
- IPC roundtrip latency.

Benchmark query set:

- Short term.
- Three-letter term.
- Common extension.
- Rare extension.
- Path filter.
- Boolean AND.
- Boolean OR.
- Negative filter.
- Date range.
- Size range.
- Regex with literal prefilter.
- Query returning huge result set.
- Query returning zero results.

## Security tests

Areas:

- Named pipe ACL.
- Client identity extraction.
- Service privilege boundary.
- MVP system-wide metadata warning and configuration path.
- Search operation allowed separately from admin operations.
- Path traversal in API.
- Remote API disabled by default.
- TLS configuration for remote mode.
- Token authentication.
- Audit logging.
- Extractor worker isolation.
- Malformed file handling.

## Fuzzing

Fuzz targets:

- Query parser.
- USN record parser.
- Snapshot manifest parser.
- IPC message parser.
- File list import parser.

## Migration tests

Every on-disk schema version requires tests:

- New version can read previous version.
- Failed migration keeps old snapshot.
- Partial migration crash recovery.
- Rebuild path after unsupported version.

## Persistence crash-order tests

Crash simulations must cover:

- WAL batch written but snapshot manifest not published.
- Snapshot directory written but manifest pointer not published.
- Manifest pointer published but journal checkpoint not written.
- Journal checkpoint write interrupted.
- Last-known-good snapshot selected after current snapshot validation failure.
- Dirty-volume state produced after journal gap or journal ID mismatch.

Each case must verify that updates are not silently lost.

## Query contract tests

MVP query tests must cover:

- Literal substring.
- Quoted phrase.
- Implicit AND.
- Unary NOT.
- `ext:`, `path:`, `type:`, `size:`, and `modified:`.
- One- and two-character terms.
- Cancellation during candidate generation and sorting.
- Invalid field diagnostics.
- Regex rejected or feature-gated until limits exist.

## Release gates

A release candidate should pass:

- All unit tests.
- All parser golden tests.
- Core Windows integration tests.
- Snapshot corruption tests.
- Service/IPC tests.
- Performance benchmarks within accepted bounds.
- Clean install/upgrade/uninstall manual tests.
- Security checklist.
- Documentation review.

## Test data generator

Build a `test-corpus` tool that can create:

- Deep directory trees.
- Wide directory trees.
- Mixed extensions.
- Unicode names.
- Long paths.
- Large files.
- Empty folders.
- Duplicate names.
- Duplicate sizes.
- Rename/move storms.
- Synthetic developer workspace.
- Synthetic Unreal/build-artifact workspace.
