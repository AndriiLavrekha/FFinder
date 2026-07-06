# Phase 11: V2 Advanced and Enterprise

Status: complete as a Phase 11 prototype/model foundation; V2 capability/threat-model/opt-in foundation, admin policy surface model, sandboxed extractor worker policy model, extraction queue model, duplicate hashing queue model, local API policy model, plugin SDK policy model, ACL-aware prototype policy model, and advanced-index migration planner are implemented. Runtime V2 execution remains deferred future-phase work.

## Purpose

Explore advanced capabilities after the filename/path indexer is reliable, maintainable, and clearly documented.

## Primary Goal

Design and prototype property indexing, content indexing, sandboxed workers, duplicate detection, local HTTP API, remote prototype, plugin SDK draft, and ACL-aware mode.

## Non-Goals

- Destabilizing V1 search correctness.
- Enabling enterprise claims without security review.
- Running untrusted content extractors in-process.
- Adding remote APIs without a threat model.

## Inputs and Dependencies

- Phase 10 stable V1 baseline.
- Security review outcomes.
- Performance data from production-like corpora.
- User demand from issues and release feedback.
- [`../07_security_privacy_legal.md`](../07_security_privacy_legal.md)
- [`../08_backlog_epics_tasks.md`](../08_backlog_epics_tasks.md) Epic 15.

## Deliverables

- Property indexing architecture.
- Content indexing architecture for selected folders.
- Sandboxed extractor worker model.
- Duplicate detection and hashing queue.
- Local HTTP API design and prototype.
- Remote search prototype with threat model.
- Plugin SDK draft.
- ACL-aware query mode design and prototype.
- Migration and opt-in strategy for advanced indexes.

Current implementation: `crates/v2-advanced` provides a tested capability gate, admin policy surface model, draft advanced-index namespace model, conservative extractor worker policy model, model-only extraction queue with backpressure/cancellation/failure isolation, model-only duplicate hashing queue with byte budgets/throttling/duplicate grouping, model-only local API policy for loopback/auth/request/rate limits, model-only plugin SDK policy for signed/reviewed/read-only manifests, fail-closed ACL prototype policy over caller-supplied snapshots, and advanced-index migration/rebuild planning. It does not enable runtime content extraction, remote APIs, plugin loading, runtime duplicate hashing, HTTP servers, OS ACL evaluation, migration execution, or ACL-aware filtering correctness claims.

Phase 11 closeout: the advanced deliverables are kept as isolated model/prototype boundaries with explicit security and runtime deferrals. Future promotion of any V2 capability requires a dedicated implementation plan, reviewed threat model, service authorization design, persistence/migration execution tests where applicable, and release-specific acceptance criteria.

## Implementation Tasks

- Write threat models for content extraction, HTTP API, remote access, plugins, and ACL-aware mode. Current implementation tracks missing/draft/reviewed threat-model status per capability.
- Provide an admin-visible policy summary for advanced capability gates. Current implementation summarizes blocked and prototype-allowed capabilities from per-capability opt-in state without enabling any runtime.
- Define property and content schemas separate from filename/path core indexes. Current implementation defines draft advanced property/content/hash namespaces separate from the core filename/path namespace.
- Design sandboxed worker process boundaries for extractors. Current implementation models an out-of-process-only extractor policy with file-size, timeout, memory, archive-depth, and extension allowlist limits before any worker launch boundary exists.
- Add extraction queue with backpressure, cancellation, and failure isolation. Current implementation models queue capacity, in-flight worker limits, queued/running cancellation, and isolated task failures without spawning worker processes.
- Prototype duplicate detection using bounded hashing work. Current implementation models hash candidate queueing, file-size and queued-byte budgets, dispatch throttling, cancellation, isolated failures, and duplicate grouping from supplied digests without opening files or hashing content.
- Design local HTTP API authentication, authorization, and request limits. Current implementation models loopback-only binding, required authentication, request-size limits, and per-minute rate limits without starting a server.
- Prototype remote search only after authentication and transport risks are documented.
- Draft plugin SDK capabilities, versioning, and review rules. Current implementation models disabled-by-default plugins, SDK version compatibility, signature/review requirements, and a read-only capability allowlist without loading plugin code.
- Prototype ACL-aware filtering with tests that represent multiple local identities. Current implementation models fail-closed authorization over caller-supplied ACL snapshots only; it does not query Windows ACLs or claim correctness.
- Define migration and rebuild behavior for optional advanced indexes. Current implementation models existing-version reuse, contiguous known migration steps, and rebuild-required decisions for missing steps or opt-in changes without executing migration work.

## Security and Clean-Room Requirements

- Treat content extraction as untrusted input processing.
- Do not run third-party extractors inside the service process.
- Require explicit opt-in for content, remote, plugin, and enterprise features.
- Do not claim ACL correctness without tests and security review.
- Keep API formats project-owned and documented.
- Avoid copying proprietary plugin, remote, or query APIs.

## Testing and Verification

- Sandbox escape and crash containment tests where practical.
- Extractor timeout, memory, and failure tests.
- Hashing queue cancellation and throttling tests.
- HTTP API authentication, authorization, size limit, and rate limit tests.
- Remote prototype threat-model review before user exposure.
- ACL-aware tests with multiple identities and denied paths.
- Migration and rebuild tests for optional indexes.
- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.

## Performance or Reliability Gates

- Advanced indexing must not block filename/path search.
- Extractor failures must not crash the service.
- Hashing and content queues must honor IO and CPU budgets.
- Remote and HTTP APIs must have request limits before exposure.
- ACL-aware mode must fail closed when identity or permission data is unavailable.

## Documentation Updates

- Add threat models and security review notes.
- Document opt-in behavior and data storage impact.
- Document API schemas only after versioning policy is accepted.
- Update contributor rules for plugins and extractors.
- Current foundation document: [`../32_v2_advanced_foundation.md`](../32_v2_advanced_foundation.md).

## Acceptance Criteria

- Each advanced capability has a documented threat model and opt-in behavior.
- Prototypes prove feasibility without weakening V1 filename/path search.
- Sandboxed worker and API boundaries are tested before release consideration.
- ACL-aware behavior is clearly labeled prototype until security review accepts it.

## Exit Criteria

- V2 features are either promoted into planned release phases with security sign-off or kept as prototypes.
- The project can maintain V1 while developing advanced capabilities in isolated modules.

Current exit status: V2 capabilities remain prototypes/models. None are promoted to release runtime behavior in Phase 11.

## Risks and Mitigations

- Risk: content indexing expands attack surface. Mitigation: sandboxed workers, opt-in roots, and strict resource limits.
- Risk: remote API creates security exposure. Mitigation: threat model, authentication, authorization, and disabled-by-default posture.
- Risk: plugin SDK creates compatibility burden. Mitigation: draft-only SDK until versioning and review rules are accepted.

## Handoff to Next Phase

Future phases should split each accepted V2 capability into its own implementation plan, with security review and migration strategy treated as entry gates.
