# Phase 04 IPC Protocol Contract

Status: Phase 04 implementation contract

Date: 2026-07-03

This document records FFinder's original local IPC contract for the Phase 04 service boundary plus later compatible Phase 05-08 payload extensions. It is a project-owned protocol and is not derived from any private tool behavior.

## Scope

Implemented in the first Phase 04 slice:

- binary IPC envelope with protocol version, request ID, client identity, and payload;
- dependency-free message encoder and decoder;
- status, search, cancellation, negotiation, and error payload shapes;
- request size limit enforcement;
- in-process service core that can be hosted by a future named-pipe server;
- owned local named-pipe name validation;
- length-prefixed pipe frame codec;
- one-shot Windows named-pipe request/response adapter;
- explicit project-owned default pipe security descriptor;
- OS-level client SID capture through named-pipe impersonation and token lookup;
- bounded dev-mode named-pipe service loop for local tests and debugging;
- status endpoint with service health, current generation, volume roots, and captured client SID;
- search endpoint wired to the Phase 03 query engine;
- explicit cancellation ID registration and cancellation responses.

Deferred:

- Windows service installation and service-control-manager integration;
- asynchronous multi-client worker pool;
- production authorization policy;
- installer/service-account ACL hardening;
- transport-level timeout policy beyond bounded client connection retry;
- live USN replay hosting.

## Envelope

Every message carries:

- `version`: currently `1`;
- `request_id`: caller-owned `u64` correlation ID;
- `client_identity`: captured local client SID string;
- `payload`: one request or response.

Unknown protocol versions are rejected with `UnsupportedVersion`. Messages larger than `MAX_REQUEST_BYTES` are rejected with `RequestTooLarge`. Malformed byte sequences are rejected with `MalformedMessage`.

## Requests

Current request payloads:

- `Negotiate { client_min_version, client_max_version }`
- `Status`
- `Search { query, page, cancellation_id }`
- `Cancel { cancellation_id }`
- `Rebuild { target, force }`
- `FolderRoots`
- `FolderRootAdd { id, path }`
- `FolderRootRemove { id }`
- `FolderRootRebuild { id, force }`
- `FolderRootWatchEvent { id, kind, path }`
- `FolderRootReconcile { id, force }`

Search requests use Phase 03 query syntax. Page requests carry `offset` and `limit`; service limits cap the maximum accepted limit.

Folder-root mutation requests are service-boundary commands. Clients must not edit service configuration storage directly to bypass service authorization.

## Responses

Current response payloads:

- `Negotiated { version }`
- `Status { health, generation, volumes, volume_statuses, client_sid }`
- `Search { generation, rows, next_offset }`
- `RebuildAccepted { target }`
- `FolderRoots { roots }`
- `FolderRootChanged { root }`
- `FolderRootRemoved { id }`
- `FolderRootRebuilt { root, generation, indexed_entries }`
- `FolderRootReconciled { root, generation, indexed_entries }`
- `Cancelled`
- `Error { code, message }`

`Status.client_sid` echoes the captured local client identity so tests and future authorization hooks can prove identity flow through the boundary.

Search rows carry result paths and source identity. Folder root statuses carry `id`, `path`, `freshness`, and optional `detail`; add mutations return stale roots until an explicit rebuild scans them. Watch-event requests are service-side intake for a future watcher host and mark roots stale/offline without mutating indexed rows. Reconcile requests rescan one configured root, replace that root's indexed rows, and still report stale roots because production watcher baseline guarantees are not implemented.

## Error Categories

Current stable error categories:

- `UnsupportedVersion`
- `MalformedMessage`
- `RequestTooLarge`
- `PageLimitExceeded`
- `InvalidQuery`
- `SearchCancelled`
- `CancellationNotFound`
- `PermissionDenied`
- `AlreadyExists`
- `NotFound`

Error messages are owned by FFinder and are not compatibility promises. Clients should branch on error categories.

## Pipe Security

Phase 04 uses an explicit SDDL descriptor for the local named-pipe server:

```text
D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;GRGW;;;AU)
```

This grants full access to LocalSystem, built-in administrators, and the pipe object owner, plus read/write access to authenticated users. Owner rights keep foreground and dev-mode hosts able to open later instances of their own pipe without widening authenticated-user access. The descriptor is project-owned and is not a final installer or enterprise authorization policy.

## Hosting Boundary

The first implementation exposes an in-process `ServiceCore`. The Windows named-pipe adapter includes a one-shot request/response host plus a bounded dev-mode loop for local tests and debugging. It proves non-admin local IPC status/search/cancel flow in tests without claiming service-control-manager integration.

Current transport constraints:

- pipe names must be project-owned `ffinder-*` local pipe segments;
- named pipes are created with the explicit default SDDL above;
- frames are `u32` little-endian payload length followed by encoded envelope bytes;
- server writes are flushed before disconnect to avoid dropping the response;
- the adapter handles one client request per server instance;
- the dev-mode loop handles a configured request count and then releases pipe handles;
- the server captures the connected client's Windows SID and ignores any client-supplied SID in the envelope.
- malformed envelope payloads and oversized frames close cleanly with transport errors.

Deferred transport work:

- multiple concurrent clients;
- long-running Windows service lifecycle and service-control-manager shutdown;
- installer/service-account-specific ACL validation;
- transport-level read/write timeout policy beyond bounded client connection retry;
- authorization decisions based on captured SID.

Future Windows service-host adapters should remain thin wrappers around `ServiceCore` so protocol behavior stays covered by contract tests.
