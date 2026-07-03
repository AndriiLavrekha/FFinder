# Phase 04: Service and IPC Foundation

Status: implemented through Phase 04 IPC foundation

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

- Minimal service-like `ServiceCore` plus bounded dev-mode named-pipe host.
- Named-pipe server and client library.
- Protocol version negotiation.
- Client identity capture.
- Request size limits and clean close behavior for bad frames.
- Structured error model.
- Status endpoint with index generation, volume state, and service health.
- Search endpoint wired to Phase 03 APIs.
- Cancellation ID support.
- Explicit default named-pipe security descriptor.

## Implementation Tasks

- Define IPC message envelopes with version, request ID, and payload type.
- Define status, search, cancellation, and error payloads.
- Implement named-pipe one-shot server and bounded dev loop with clean handle release.
- Capture client identity and expose it to future authorization decisions.
- Apply default request size limits.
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
- Permission tests for allowed clients where practical; denied-client and service-account tests are deferred to installer/service hardening.
- Multi-request dev-loop tests.
- Cancellation tests.
- Service start/stop smoke test on Windows.
- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.

## Performance or Reliability Gates

- IPC server must avoid unbounded per-client memory growth.
- Production multi-client behavior is deferred; the Phase 04 dev host must not leak handles between bounded requests.
- Unknown versions and malformed messages must return structured errors or close cleanly.
- Dev-mode service shutdown must release pipe handles. Persistence locks are introduced when Phase 05 hosts replay/indexing work.

## Documentation Updates

- Document IPC envelope and error categories.
- Document named-pipe protocol versioning and ACL defaults.
- Update security docs with local metadata visibility and client boundary behavior.

## Acceptance Criteria

- A non-admin CLI or test client can request service status.
- Search requests can be issued through IPC against a test index.
- Version mismatch, malformed request, oversized request, and cancellation paths are tested.
- Client identity capture is implemented with OS-level named-pipe impersonation and token lookup.
- Default pipe security descriptor is explicit and covered by tests.

## Exit Criteria

- Phase 05 can host indexing and replay behind `ServiceCore` and expose status/search through the existing named-pipe adapter.
- Phase 06 and Phase 07 can build clients against stable IPC contracts.
- Windows service-control-manager integration, production authorization, multi-client worker pools, and installer/service-account ACL hardening are explicitly deferred.

## Risks and Mitigations

- Risk: IPC contract churn breaks clients. Mitigation: version envelopes and contract tests.
- Risk: service becomes a privilege escalation surface. Mitigation: minimal commands, request limits, identity capture, and pipe ACL tests.
- Risk: dev harness diverges from Windows service behavior. Mitigation: shared service core with thin hosting adapters.

## Handoff to Next Phase

Phase 05 receives a service boundary capable of hosting replay loops, publishing index generations, and serving status/search requests safely.
