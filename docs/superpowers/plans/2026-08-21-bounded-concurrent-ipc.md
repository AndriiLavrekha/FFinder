# Bounded Concurrent Local IPC Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Serve local named-pipe clients concurrently with bounded connection/queue capacity while keeping `ServiceCore` single-owner and returning a framed overload response at capacity.

**Architecture:** Extend `ffinder-ipc` with a bounded transport runtime. The acceptor owns interruptible overlapped admission; each admitted connection has a bounded worker lifecycle for pipe I/O; a single dispatcher owns `ServiceCore` and processes dispatch messages in order. `ffinder-service-host` passes explicit limits into both the normal shutdown host and autonomous tick host.

**Tech Stack:** Rust standard library threads, `std::sync::mpsc::SyncSender`/`Receiver`, Win32 named pipes and overlapped I/O, existing dependency-free FFinder IPC codec and MSVC-pinned PowerShell verification.

## Global Constraints

- Keep the local pipe SDDL `D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;GRGW;;;AU)` unchanged.
- Keep identification-level SQOS, `MAX_REQUEST_BYTES`, `PipeFrame::MAX_PAYLOAD_BYTES`, request validation, client SID capture, cancellation, and shutdown authorization unchanged.
- Keep `ServiceCore` single-owner; do not add a global lock or a second service instance.
- Use only bounded queues and bounded worker admission; do not add remote transport or an async runtime.
- Preserve non-Windows compile behavior: named-pipe APIs remain `UnsupportedPlatform` outside Windows.
- Use `rtk` for shell commands and `scripts/verify-rust.ps1` for full verification.

### Task 1: Add the overload protocol value and transport limits

**Files:**
- Modify: `crates/ipc/src/lib.rs:418-435` (`IpcErrorCode`) and codec mappings near `2284-2315`.
- Modify: `crates/ipc/src/lib.rs` near `NamedPipeDevServer` to add public limit types.
- Test: `crates/ipc/tests/protocol.rs` and `crates/ipc/tests/named_pipe_transport.rs`.

**Interfaces:**
- Add `IpcErrorCode::Overloaded` with wire value `11`; decode value `11` back to the same variant.
- Add `ConcurrentServerLimits { max_active_connections: usize, max_queued_requests: usize }` with `new`, accessors, and `for_tests`; production defaults must be finite and nonzero.
- `IpcResponse::Error { code: IpcErrorCode::Overloaded, message: "service is temporarily at capacity" }` is the stable framed overload result.

- [ ] **Step 1: Write failing codec tests**

```rust
#[test]
fn overload_error_roundtrips_through_the_ipc_codec() {
    let envelope = IpcEnvelope::response(
        RequestId::new(41),
        IpcResponse::Error {
            code: IpcErrorCode::Overloaded,
            message: "service is temporarily at capacity".to_owned(),
        },
    );
    assert_eq!(IpcEnvelope::decode(&envelope.encode()), Ok(envelope));
}
```

- [ ] **Step 2: Run the focused protocol test and verify it fails**

Run: `rtk powershell -NoProfile -ExecutionPolicy Bypass -Command "cargo test -p ffinder-ipc --test protocol overload_error_roundtrips_through_the_ipc_codec"`

Expected: FAIL because the overload error variant and wire mapping do not exist.

- [ ] **Step 3: Implement the enum, mapping, and finite limits type**

Use a new wire value after `NotFound`, return `IpcErrorCode::Overloaded` from `decode_error_code(11)`, and make `ConcurrentServerLimits::new` reject zero values through a constructor returning `Option<Self>` so the transport cannot start with an unusable bound.

- [ ] **Step 4: Run focused protocol and limit tests**

Run: `rtk powershell -NoProfile -ExecutionPolicy Bypass -Command "cargo test -p ffinder-ipc --test protocol"`

Expected: PASS, including the new round-trip and zero-limit rejection coverage.

- [ ] **Step 5: Commit the protocol checkpoint**

```text
git add crates/ipc/src/lib.rs crates/ipc/tests/protocol.rs crates/ipc/tests/named_pipe_transport.rs
git commit -m "feat: add bounded IPC server limits"
```

### Task 2: Build the single-owner concurrent transport runtime

**Files:**
- Modify: `crates/ipc/src/lib.rs` around `NamedPipeDevServer`, `serve_connected_request`, and `serve_until_stopped_platform`.
- Test: `crates/ipc/tests/named_pipe_transport.rs`.

**Interfaces:**
- Add `NamedPipeDevServer::serve_until_stopped_concurrent(pipe, service, stop, limits)`.
- Add `NamedPipeDevServer::serve_until_stopped_concurrent_with_tick(pipe, service, stop, limits, tick_interval, tick)` for autonomous hosting.
- Keep existing sequential methods unchanged for compatibility and deterministic small tests.
- Internally use a `DispatchItem { request_id, client_sid, client_is_admin, request, reply }`, a `SyncSender<DispatchItem>` bounded by `max_queued_requests`, and a single dispatcher owner of `&ServiceCore`.

- [ ] **Step 1: Write failing transport tests for concurrency and overload**

Add Windows tests that start the concurrent server with `ConcurrentServerLimits::new(1, 1)`, keep the first client in a partial-frame exchange, connect a second client, and assert `IpcErrorCode::Overloaded`. Add a separate test with two status clients and a limit of two proving both complete while one pipe client is held open. Cover queue-full behavior with a direct bounded-dispatch unit test using a synthetic `DispatchItem`, avoiding a production delay hook. Use unique pipe names and join the server thread in every test.

- [ ] **Step 2: Run the focused Windows transport tests to capture RED evidence**

Run: `rtk powershell -NoProfile -ExecutionPolicy Bypass -Command "cargo test -p ffinder-ipc --test named_pipe_transport -- concurrent"`

Expected: FAIL because the concurrent server API and overload path do not exist.

- [ ] **Step 3: Extract request decoding from service dispatch**

Refactor the current `serve_connected_request` logic into a transport-only read/decode function and a response-write function. The decode function must capture the OS client identity and reject response envelopes; only the dispatcher may call `handle_request_for_client`.

- [ ] **Step 4: Implement bounded admission and dispatch**

Create the bounded `SyncSender` queue and active-connection counter. On a full queue or exhausted active bound, send the framed `Overloaded` error with the decoded request id, complete the stop-aware `WriteFile`, disconnect, and release the active slot. Do not call `FlushFileBuffers` in the concurrent response path: successful write completion is the delivery boundary, and waiting for an unread client to consume the pipe would violate bounded shutdown. Keep malformed/truncated frames on the existing per-connection failure path.

- [ ] **Step 5: Implement worker cleanup and stop joining**

Admitted workers own their pipe and reply receiver. Track worker completion through a bounded completion channel and a reaper so finished workers do not accumulate join handles. On stop or authorized shutdown, stop admission, close dispatch, cancel pending overlapped I/O, reap workers, and return only after all owned threads exit. The server may interrupt a response write; it must not wait for a client read after `WriteFile` has completed. Document any `Send` boundary for the Win32 pipe handle with the existing raw-handle ownership invariant.

- [ ] **Step 6: Preserve periodic ticks in the dispatcher loop**

For the tick variant, use a timed receive so the dispatcher invokes the existing callback at least once per interval while no request is queued. After each dispatch, check `service.shutdown_requested()` and close admission after an accepted shutdown response has been delivered.

- [ ] **Step 7: Run focused IPC tests and inspect for regressions**

Run: `rtk powershell -NoProfile -ExecutionPolicy Bypass -Command "cargo test -p ffinder-ipc --test protocol --test named_pipe_transport"`

Expected: PASS on Windows; non-Windows builds continue to compile with unsupported-platform stubs.

- [ ] **Step 8: Commit the transport checkpoint**

```text
git add crates/ipc/src/lib.rs crates/ipc/tests/named_pipe_transport.rs
git commit -m "feat: serve local IPC connections concurrently"
```

### Task 3: Integrate bounded serving into the service host

**Files:**
- Modify: `crates/ffinder-service-host/src/lib.rs` in `run_service_host_until_shutdown`, `run_service_host_autonomous`, and host configuration parsing.
- Test: `crates/ffinder-service-host/tests/serve.rs` and `crates/ffinder-service-host/tests/autonomous_runtime.rs`.

**Interfaces:**
- Add `ServiceHostLimits` containing `ConcurrentServerLimits` with production and test constructors.
- Add explicit CLI/config fields `max_active_connections` and `max_queued_requests`, defaulting to the transport production values and rejecting zero.
- Pass the same limits to normal shutdown serving and autonomous tick serving; do not change watcher/reconciliation budgets.

- [ ] **Step 1: Write failing host integration tests**

Add a test that starts `run_service_host_until_shutdown` with test limits, sends status concurrently from several clients, asserts successful status responses plus at least one overload response under a one-worker limit, then sends authorized shutdown and asserts the host joins. Add the same shutdown/stop assertion to the autonomous host path to prove watcher ticks do not strand workers.

- [ ] **Step 2: Run focused service-host tests and verify RED**

Run: `rtk powershell -NoProfile -ExecutionPolicy Bypass -Command "cargo test -p ffinder-service-host --test serve --test autonomous_runtime concurrent"`

Expected: FAIL because host limits and concurrent serving are not wired.

- [ ] **Step 3: Add host limits and route both runtime paths**

Construct `ServiceHostLimits` from parsed configuration, pass it to the new IPC concurrent methods, and preserve the existing report count and folder-config path. Keep the autonomous tick closure on the dispatcher owner thread.

- [ ] **Step 4: Verify host lifecycle behavior**

Run: `rtk powershell -NoProfile -ExecutionPolicy Bypass -Command "cargo test -p ffinder-service-host --test serve --test autonomous_runtime"`

Expected: PASS, including authorized shutdown and stop-signal joins.

- [ ] **Step 5: Commit the service-host checkpoint**

```text
git add crates/ffinder-service-host/src/lib.rs crates/ffinder-service-host/tests/serve.rs crates/ffinder-service-host/tests/autonomous_runtime.rs
git commit -m "feat: bound concurrent service host IPC"
```

### Task 4: Cover adversarial clients and client-facing overload behavior

**Files:**
- Modify: `crates/ipc/tests/named_pipe_transport.rs`.
- Modify: `crates/ffinder-gui/src/lib.rs` and `crates/ffinder-cli/src/lib.rs` only if their existing error mapping cannot distinguish `IpcErrorCode::Overloaded`.
- Test: `crates/ffinder-gui/tests/gui_state.rs` and `crates/ffinder-cli/tests/automation_cli.rs`.

**Interfaces:**
- Map overload to existing service-busy/disconnected presentation paths without treating it as permission denial, malformed input, or a successful response.
- Do not add automatic retry in this task; clients may expose the existing retry/action affordances.

- [ ] **Step 1: Add failing regression tests**

Cover a slow client that sends only a partial frame, an oversized frame, cancellation while another request is queued, unauthorized shutdown while other clients are active, authorized shutdown racing with a new connection, and GUI/CLI overload mapping.

- [ ] **Step 2: Run focused consumer tests and capture RED**

Run: `rtk powershell -NoProfile -ExecutionPolicy Bypass -Command "cargo test -p ffinder-gui --test gui_state; cargo test -p ffinder-cli --test automation_cli"`

Expected: any missing overload mapping or lifecycle behavior fails with a targeted assertion.

- [ ] **Step 3: Implement only the required error mapping and race fixes**

Keep transport failures isolated per connection, ensure every capacity permit is released on decode/write/reply failure, and preserve the existing shutdown authorization result.

- [ ] **Step 4: Run all focused suites**

Run: `rtk powershell -NoProfile -ExecutionPolicy Bypass -Command "cargo test -p ffinder-ipc; cargo test -p ffinder-service-host; cargo test -p ffinder-gui; cargo test -p ffinder-cli"`

Expected: PASS with no ignored newly-added lifecycle tests.

- [ ] **Step 5: Commit the adversarial coverage checkpoint**

```text
git add crates/ipc/tests crates/ffinder-service-host/tests crates/ffinder-gui crates/ffinder-cli
git commit -m "test: cover concurrent IPC lifecycle races"
```

### Task 5: Documentation and full verification

**Files:**
- Modify: `docs/06_testing_and_quality_strategy.md` to record bounded concurrent local IPC coverage.
- Modify: `docs/33_remaining_work.md` and the Task 9 checklist in `docs/superpowers/plans/2026-07-26-next-iteration.md`.
- Modify: `project-progress/Progress.md` and the six FFinder Obsidian notes at kickoff/completion checkpoints.

- [ ] **Step 1: Document the operational limits and test matrix**

Record the finite active/queued defaults, framed overload semantics, unchanged local-only boundary, and the slow/malformed/cancellation/shutdown race matrix.

- [ ] **Step 2: Run formatting and whitespace checks**

Run: `rtk cargo fmt --all -- --check` and `rtk git diff --check`

Expected: both exit 0.

- [ ] **Step 3: Run the full repository verifier**

Run: `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\\scripts\\verify-rust.ps1`

Expected: PASS with the final test count recorded in `project-progress/Progress.md`.

- [ ] **Step 4: Review the final diff and update progress**

Confirm no ACL, protocol-security, remote-transport, or unbounded-queue scope drift; update Resume Snapshot, Next Action, Blockers, `Tasks.md`, `Decisions.md`, `Research.md`, `Open Questions.md`, `Overview.md`, and `Session Log.md`.

- [ ] **Step 5: Commit documentation and verification records**

```text
git add docs/06_testing_and_quality_strategy.md docs/33_remaining_work.md docs/superpowers/plans/2026-07-26-next-iteration.md project-progress/Progress.md
git commit -m "docs: record bounded IPC completion"
```
