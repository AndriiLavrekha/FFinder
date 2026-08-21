# Bounded Concurrent Local IPC Design

**Status:** Approved for implementation kickoff  
**Scope:** Task 9 in `docs/superpowers/plans/2026-07-26-next-iteration.md`

## Goal

Allow multiple local GUI and CLI clients to connect concurrently without allowing unbounded client, thread, or queued-request growth. Preserve the existing local-only security boundary, framed request limits, client identity capture, cancellation contract, and interruptible service shutdown.

## Decisions

- Overload is reported as a normal framed IPC response, not as a dropped connection. Add a stable `Overloaded` response/error representation and cover it in codec tests.
- `ServiceCore` remains single-owner. It is not made broadly `Sync`, and its interior-mutability model is not widened with a global lock.
- Pipe connection work is concurrent; request dispatch remains serialized through the service owner. This keeps filesystem/index mutations and cancellation bookkeeping ordered while allowing slow clients to stop blocking unrelated clients.
- Admission is bounded by both active connection workers and queued dispatch items. A client that cannot be admitted receives the overload response and is disconnected cleanly.
- The existing pipe SDDL, identification-level SQOS, maximum frame size, request validation, and authorization checks remain unchanged.
- Stop and authorized shutdown close admission, wake the dispatcher, cancel pending connection I/O, and join worker/dispatcher threads before the host reports success.

## Architecture

The transport owns a bounded server runtime. The acceptor creates an overlapped pipe instance and admits a connection only while capacity is available. An admitted worker owns that pipe for one request/response exchange: it reads the frame, captures the client SID and administrator membership, decodes the envelope, and sends a dispatch item to the single service-owner loop. The worker then waits for the matching response, writes it through the stop-aware overlapped path, and disconnects.

The dispatcher owns `ServiceCore` and is the only code allowed to call `handle_request_for_client`. It processes dispatch items in arrival order and returns the response through a bounded per-request reply channel. Cancellation remains an ordinary IPC request and retains the existing service-core semantics. An accepted `Shutdown` response signals shared stop state; the dispatcher stops admitting new work, completes the shutdown response, and the host joins all workers.

The overload path is deliberately cheap: if the active-worker or dispatch-queue bound is exhausted, the connection handler writes a framed overload response using the request id when it has been decoded. Concurrent response delivery uses stop-aware writes and disconnects after successful `WriteFile` completion; it does not call `FlushFileBuffers`, because an unread client must not be able to hold shutdown indefinitely. If the client has not supplied a valid request frame, the connection is closed using the existing malformed/truncated transport behavior. No request is silently discarded after successful decode.

## Lifecycle and failure handling

1. The acceptor checks the stop signal and capacity before publishing a new worker.
2. A worker has bounded admission and owns all pipe I/O for its connection.
3. A slow or malformed client consumes only its admitted worker slot; it cannot block the acceptor or service dispatcher.
4. Dispatcher send failure causes the worker to close its connection and releases its slot; the service remains alive.
5. Worker panic or transport failure is converted to the existing transport error/reporting path and cannot strand the capacity permit.
6. Stop signal cancels pending overlapped accept/read/write operations, closes the dispatch channel, and joins workers. Authorized shutdown follows the same join path after the response write completes or is interrupted; the server does not wait for the client to read the response.
7. The service host reports successfully dispatched requests only after all owned runtime threads have exited.

No remote transport, relaxed ACL, automatic retry, unbounded queue, or second service state instance is introduced.

## Testing strategy

Transport tests will cover simultaneous status/search requests, deterministic overload with request-id correlation, a slow client not blocking another client, malformed and oversized clients releasing capacity, cancellation during another request, authorized shutdown during connection/I/O races, and unchanged identity capture and authorization.

Service-host tests will exercise the bounded runtime through both the simple shutdown host and the autonomous watcher/reconciliation host. GUI/CLI contract tests will verify that overload is surfaced as service-busy/unavailable feedback rather than permission denial or malformed-pipe failure.

Verification remains the repository-standard rustup-pinned MSVC path: focused `ffinder-ipc` and `ffinder-service-host` tests first, then formatting, diff checks, and `scripts/verify-rust.ps1`.
