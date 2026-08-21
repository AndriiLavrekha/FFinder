# Task 9 final review fix report

Date: 2026-08-21

## Scope

This wave resolves every finding in the final review package
`review-1a10558..cf53662.diff`. It preserves the approved concurrent response
boundary: successful `WriteFile` completion is delivery, and the concurrent
path does not call `FlushFileBuffers`.

## Findings, roots, and fixes

1. **CRITICAL — pending overlapped accept state could outlive stack storage.**
   `cancel_pending_overlapped` used a bounded event wait after a failed or
   racing `CancelIo`. On timeout it returned while the kernel could still hold
   references to the stack `OVERLAPPED`, event handle, and pipe handle.
   The helper now always calls `GetOverlappedResult(..., TRUE)` after its
   best-effort cancellation request, retaining all state until the operation
   has completed. A feature-gated, pipe-scoped hook simulates cancellation
   being unavailable and proves the connection is safely drained before its
   state is released.

2. **IMPORTANT — a completed connection could be lost at the 50 ms boundary.**
   The timeout branch cancelled and returned `TimedOut` unconditionally.
   It now drains the overlapped operation and returns `Connected` when
   `GetOverlappedResult` reports a successful connection; it returns
   `TimedOut` only for a completed cancellation/I/O failure. The cancellation
   regression deterministically completes a client connection after the
   timeout boundary and verifies a framed status reply.

3. **IMPORTANT — an over-capacity partial client could block admission.**
   The acceptor synchronously decoded an overload request. A client that sent a
   partial frame therefore blocked the acceptor and held an uncounted
   connection, preventing a later valid client from progressing. Overload
   decoding now runs in a separately accounted, stop-aware worker lane bounded
   to `max_active_connections`; with the production 64 active limit, there can
   be at most 64 admitted workers and 64 overload workers. When that finite
   overload lane is full, newly accepted pipes are closed before decoding, so
   the acceptor remains available and no decoded request is discarded. The
   saturation regression holds both an admitted and overload partial client,
   releases capacity, and verifies that a later status client is admitted.

4. **IMPORTANT — feature-gated coverage was absent from the release gates.**
   `scripts/verify-rust.ps1` and Windows CI now run IPC clippy and the named
   pipe transport suite with `test-dispatch-barrier` explicitly enabled.

5. **MINOR — sequential response envelopes disconnected without a frame.**
   Decode now exposes the envelope kind. Sequential serving responds to a
   response envelope with a request-correlated framed
   `IpcErrorCode::MalformedMessage`; concurrent and overload workers retain
   their isolated malformed-input close behavior. The new regression verifies
   the sequential framed error exactly.

6. **MINOR — completion records.**
   Every detailed Task 9 plan checkbox is marked complete. The six FFinder
   Obsidian notes have `updated: 2026-08-21` frontmatter, while existing
   Progress/docs completion records remain intact.

## TDD evidence

RED tests on the pre-fix behavior:

- `sequential_server_returns_framed_malformed_message_for_response_envelope`
  received EOF rather than a framed error.
- `concurrent_server_admits_status_after_partial_overload_client_releases_capacity`
  joined with `served == 0` rather than the expected `1` because the acceptor
  was blocked decoding the overload client.
- The feature-enabled cancellation regression initially failed to compile
  because its test hook did not exist.

GREEN after the implementation:

- Default named-pipe transport suite: 29 passed.
- Feature-enabled named-pipe transport suite: 31 passed, including the
  cancellation-boundary and overload-partial regressions.

## Verification

All commands completed successfully on stable MSVC (Windows):

- `cargo test -p ffinder-ipc --test named_pipe_transport` — 29 passed.
- `cargo test -p ffinder-ipc --features test-dispatch-barrier --test named_pipe_transport` — 31 passed.
- `cargo test -p ffinder-ipc --test protocol` — 21 passed.
- `cargo test -p ffinder-service-host --test autonomous_runtime` — 6 passed.
- `cargo test -p ffinder-service-host --test serve` — 5 passed.
- `cargo test -p ffinder-gui --test gui_state` — 52 passed.
- `cargo test -p ffinder-cli --test automation_cli` — 30 passed.
- `scripts/verify-rust.ps1` — passed: stable-MSVC format, workspace clippy,
  feature-enabled IPC clippy, workspace tests, and feature-enabled IPC tests.
- `cargo fmt --all -- --check` — passed.
- `git diff --check` — passed.

Final source review confirmed that the concurrent response path remains on the
no-`FlushFileBuffers` boundary and that ACL, SQOS, authorization, and existing
connection/queue limits were not changed.

## Files in this wave

- `.github/workflows/ci.yml`
- `crates/ipc/src/lib.rs`
- `crates/ipc/tests/named_pipe_transport.rs`
- `docs/superpowers/plans/2026-08-21-bounded-concurrent-ipc.md`
- `scripts/verify-rust.ps1`
