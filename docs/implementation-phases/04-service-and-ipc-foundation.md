# Phase 04: Service and IPC Foundation

Status: planned execution reference

## Purpose

Establish the production boundary between privileged indexing work and unprivileged clients.

## Primary Goal

Introduce a minimal Windows service or service-like daemon and named-pipe IPC with version negotiation, identity capture, request limits, structured errors, and a status endpoint.

## Non-Goals

- Complete journal replay hardening.
- Full installer integration.
- GUI implementation.
- Remote HTTP API.
- Enterprise ACL-aware filtering.

## Inputs and Dependencies

- Phase 02 model and persistence APIs.
- Phase 03 query request and response types.
- [`../13_decision_log.md`](../13_decision_log.md) IPC baseline.
- [`../07_security_privacy_legal.md`](../07_security_privacy_legal.md)
- [`../08_backlog_epics_tasks.md`](../08_backlog_epics_tasks.md) Epic 8.
- [`04-ipc-protocol.md`](04-ipc-protocol.md) Phase 04 protocol contract.

## Deliverables

- Minimal service crate or daemon harness.
- Named-pipe server and client library.
- Protocol version negotiation.
- Client identity capture.
- Request size, concurrency, and timeout limits.
- Structured error model.
- Status endpoint with index generation, volume state, and service health.
- Search endpoint wired to Phase 03 APIs.
- Cancellation ID support.

## Implementation Tasks

- Define IPC message envelopes with version, request ID, and payload type.
- Define status, search, cancellation, and error payloads.
- Implement named-pipe server lifecycle with graceful shutdown.
- Capture client identity and expose it to authorization decisions.
- Apply default request size and concurrency limits.
- Convert internal errors into stable structured IPC errors.
- Add status request handling before adding search handling.
- Add search request handling with paging and generation IDs.
- Add cancellation registration and cleanup.
- Provide a dev-mode service runner for tests and local debugging.

## Security and Clean-Room Requirements

- Use project-owned protocol messages.
- Do not reverse engineer or mimic private IPC behavior from other tools.
- Configure named-pipe ACLs deliberately and test normal-user access.
- Keep admin-only operations isolated in the service.
- Capture client identity even if MVP authorization remains coarse.
- Bound request sizes and reject unknown protocol versions safely.

## Testing and Verification

- IPC serialization and version negotiation tests.
- Status endpoint contract tests.
- Search endpoint contract tests using a fake or temporary index.
- Permission tests for allowed and denied clients where practical.
- Multi-client query tests.
- Cancellation tests.
- Service start/stop smoke test on Windows.
- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.

## Performance or Reliability Gates

- IPC server must avoid unbounded per-client memory growth.
- A slow client must not block unrelated clients.
- Unknown versions and malformed messages must return structured errors or close cleanly.
- Service shutdown must release pipe handles and persistence locks.

## Documentation Updates

- Document IPC envelope and error categories.
- Add an ADR for named-pipe protocol versioning and ACL defaults.
- Update security docs with local metadata visibility and client boundary behavior.

## Acceptance Criteria

- A non-admin CLI or test client can request service status.
- Search requests can be issued through IPC against a test index.
- Version mismatch, malformed request, oversized request, and cancellation paths are tested.
- Client identity capture is implemented or explicitly represented in the contract.

## Exit Criteria

- Phase 05 can run indexing and replay inside the service boundary.
- Phase 06 and Phase 07 can build clients against stable IPC contracts.

## Risks and Mitigations

- Risk: IPC contract churn breaks clients. Mitigation: version envelopes and contract tests.
- Risk: service becomes a privilege escalation surface. Mitigation: minimal commands, request limits, identity capture, and pipe ACL tests.
- Risk: dev harness diverges from Windows service behavior. Mitigation: shared service core with thin hosting adapters.

## Handoff to Next Phase

Phase 05 receives a service boundary capable of hosting replay loops, publishing index generations, and serving status/search requests safely.
