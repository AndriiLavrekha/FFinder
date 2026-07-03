# Phase 04 IPC Protocol Contract

Status: initial implementation contract

Date: 2026-07-03

This document records FFinder's original local IPC contract for the Phase 04 service boundary. It is a project-owned protocol and is not derived from any private tool behavior.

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
- OS-level client SID capture through named-pipe impersonation and token lookup;
- status endpoint with service health, current generation, volume roots, and captured client SID;
- search endpoint wired to the Phase 03 query engine;
- explicit cancellation ID registration and cancellation responses.

Deferred:

- pipe ACL defaults;
- Windows service installation and service-control-manager integration;
- asynchronous multi-client worker pool;
- production authorization policy;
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

Search requests use Phase 03 query syntax. Page requests carry `offset` and `limit`; service limits cap the maximum accepted limit.

## Responses

Current response payloads:

- `Negotiated { version }`
- `Status { health, generation, volumes, client_sid }`
- `Search { generation, item_ids, next_offset }`
- `Cancelled`
- `Error { code, message }`

`Status.client_sid` echoes the captured local client identity so tests and future authorization hooks can prove identity flow through the boundary.

## Error Categories

Current stable error categories:

- `UnsupportedVersion`
- `MalformedMessage`
- `RequestTooLarge`
- `PageLimitExceeded`
- `InvalidQuery`
- `SearchCancelled`
- `CancellationNotFound`

Error messages are owned by FFinder and are not compatibility promises. Clients should branch on error categories.

## Hosting Boundary

The first implementation exposes an in-process `ServiceCore`. The initial Windows named-pipe adapter is intentionally a one-shot request/response host around that core. It proves non-admin local IPC status flow in tests without claiming production service hosting.

Current transport constraints:

- pipe names must be project-owned `ffinder-*` local pipe segments;
- frames are `u32` little-endian payload length followed by encoded envelope bytes;
- server writes are flushed before disconnect to avoid dropping the response;
- the adapter handles one client request per server instance;
- the server captures the connected client's Windows SID and ignores any client-supplied SID in the envelope.

Deferred transport work:

- explicit security descriptors and ACL tests;
- server loop lifecycle and graceful shutdown;
- multiple concurrent clients;
- transport-level timeout policy beyond bounded client connection retry;
- authorization decisions based on captured SID.

Future Windows service-host adapters should remain thin wrappers around `ServiceCore` so protocol behavior stays covered by contract tests.
