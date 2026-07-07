# V2 Capability Promotion Plan Template

> Copy this file to `docs/superpowers/plans/<date>-v2-<capability>-promotion.md` before promoting any Phase 11 prototype capability into runtime behavior.

## Goal

Promote one V2 capability from model-only/prototype status to reviewed runtime implementation.

Capability:

- Property/content extraction
- Duplicate hashing
- Local HTTP API
- Remote search
- Plugin loading
- ACL-aware filtering
- Advanced-index migration execution

## Required Preconditions

- [ ] Threat model is reviewed and linked.
- [ ] Explicit opt-in storage and UX are defined.
- [ ] Service authorization boundary is defined and tested.
- [ ] Persistence, migration, rollback, and cleanup behavior are defined.
- [ ] Failure isolation and cancellation behavior are defined.
- [ ] Release acceptance criteria are documented.
- [ ] Known limitations and troubleshooting docs are updated.

## First Tests

Add focused failing tests before production runtime code.

- [ ] Capability is disabled by default.
- [ ] Missing opt-in is rejected.
- [ ] Missing or unreviewed threat model is rejected.
- [ ] Unauthorized caller cannot perform the operation.
- [ ] Cancellation or timeout releases resources.
- [ ] Failure is isolated to the specific request/work item.
- [ ] Persistence or migration failure does not corrupt existing index state.

## Implementation Boundary

Define the exact crate/module that owns the runtime boundary. Raw OS handles, network sockets, plugin code, file content, or ACL state must not leak outside that boundary without conversion to project-owned types.

## Verification Plan

- [ ] Focused crate tests.
- [ ] Affected IPC/CLI/GUI tests.
- [ ] Affected clippy.
- [ ] `rtk cargo fmt --all`.
- [ ] `rtk git diff --check`.
- [ ] `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.
- [ ] Manual/elevated/release validation, if required, recorded as manual evidence.

## Rollout Decision

State whether the capability remains behind an experimental flag, an admin policy setting, or a per-user opt-in. Do not enable by default in the same slice unless a separate release decision accepts the risk.
