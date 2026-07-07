# V2 Advanced Foundation

Status: Phase 11 foundation slice complete

This document records the first V2 advanced/enterprise boundary. It is a project-owned planning and gate model only; it does not enable content indexing, remote search, plugin loading, or ACL-aware runtime behavior.

Phase 11 is complete as a prototype/model foundation. Runtime execution for content extraction, hashing, local/remote APIs, plugin loading, ACL-aware filtering, and advanced-index migration remains deferred until a future phase accepts dedicated security, authorization, persistence, and release criteria.

Future promotion work must start from [`superpowers/plans/v2-capability-promotion-template.md`](superpowers/plans/v2-capability-promotion-template.md). The template requires a reviewed threat model, explicit opt-in storage, service authorization tests, persistence/migration behavior, failure isolation, release criteria, and fresh verification before any model-only capability becomes runtime behavior.

## Implemented Boundary

Implemented in `crates/v2-advanced`:

- `AdvancedCapability`: property indexing, content indexing, sandboxed extractor workers, duplicate detection, local HTTP API, remote search, plugin SDK, and ACL-aware mode.
- `ThreatModelStatus`: `missing`, `draft`, and `reviewed`.
- `CapabilityGate`: default-disabled capability gates that require explicit opt-in and security review.
- `CapabilityGateDecision`: blocked or prototype-allowed decisions with stable blocker reasons.
- `AdvancedAdminPolicySurface`: admin-facing summary model for blocked and prototype-allowed advanced capabilities from per-capability opt-in state.
- `AdvancedIndexSchema`: draft namespaces for property, content, and hash indexes that remain separate from the V1 filename/path namespace.
- `ExtractorWorkerPolicy`: draft sandboxed extractor policy requiring out-of-process isolation and bounded resources before any content extraction runtime exists.
- `ExtractionQueue`: draft model for queued extractor work with backpressure, bounded in-flight dispatch, cancellation state, and failure isolation before any worker runtime exists.
- `HashQueue`: draft duplicate-detection hashing queue model with file-size limits, queued-byte budget, dispatch throttling, cancellation state, failure isolation, and duplicate grouping from completed digests before any hashing runtime exists.
- `LocalApiPolicy`: draft local HTTP API policy model requiring loopback-only binding, authentication, request-size limits, and rate limits before any server runtime exists.
- `PluginPolicy`: draft plugin SDK policy model that keeps plugins disabled by default and requires signed, reviewed, compatible, read-only manifests before prototype allowance.
- `AclPolicy`: draft ACL-aware authorization model over caller-supplied ACL snapshots, with fail-closed behavior and no OS ACL lookup.
- `AdvancedIndexMigrationPlanner`: draft optional advanced-index schema migration/rebuild planner that chooses existing, known contiguous migration steps, or fail-safe rebuild without running migrations.

## Current Gate Policy

Every Phase 11 capability starts with:

- `enabled_by_default = false`;
- explicit opt-in required;
- security review required;
- threat model status `missing`.

A capability can be considered prototype-allowed only when the caller explicitly opts in and the threat model is reviewed. Even then, the gate does not mark runtime behavior enabled by default.

Stable blocker reasons currently include:

- `threat_model_missing`;
- `security_review_missing`;
- `explicit_opt_in_missing`.

## Admin Policy Surface Model

The Phase 11 draft admin policy surface is read-only and model-only:

- it evaluates existing capability gates with per-capability opt-in state;
- it reports blocked capabilities and stable blocker reasons;
- it reports reviewed, opted-in capabilities as prototype-allowed;
- it records whether any runtime was enabled.

The current implementation never enables runtime behavior from this surface. It is intended for future diagnostics/settings/admin UX without granting advanced capability access by itself.

## Extractor Worker Policy

The Phase 11 draft extractor policy is intentionally conservative:

- isolation mode: out-of-process only;
- maximum file size: 16 MiB;
- timeout: 2,000 ms per request;
- memory limit: 128 MiB;
- archive depth: 0;
- allowed extensions: `txt`, `md`, and `log`.

The policy can evaluate a proposed extraction request and reject it with stable reasons:

- `extension_not_allowed`;
- `file_too_large`;
- `archive_depth_exceeded`.

Allowed policy decisions still do not start a runtime. They only prove that a later worker-launch boundary has a valid request shape.

## Extraction Queue Model

The Phase 11 draft extraction queue is also model-only:

- default queue capacity: 128 queued requests;
- default in-flight worker limit: 2;
- queue-full requests are rejected with `queue_full`;
- dispatch only moves work from queued to in-flight when capacity is available;
- queued tasks can be cancelled before dispatch;
- running tasks can be marked cancellation-requested without affecting other tasks;
- failed tasks record stable failure reasons and release in-flight capacity.

The queue does not spawn workers, read files, hash content, or schedule OS work. It only models the state transitions needed before a later runtime implementation can be reviewed.

## Duplicate Hashing Queue Model

The Phase 11 draft hashing queue is bounded and model-only:

- default queued candidate capacity: 1,024;
- default in-flight hashing limit: 2;
- maximum file size: 1 GiB per candidate;
- default queued-byte budget: 8 GiB;
- queue-full requests are rejected with `queue_full`;
- oversized files are rejected with `file_too_large`;
- queued-byte budget overflows are rejected with `queue_byte_budget_exceeded`;
- dispatch requires both an in-flight slot and an explicit byte budget;
- queued and in-flight cancellation are modeled separately;
- failed tasks record stable failure reasons and release in-flight capacity;
- completed digests can be grouped into duplicate candidate groups.

The hash queue does not open files, read bytes, compute digests, or schedule background work. Completed digests are supplied by a caller so the model can prove duplicate grouping semantics without runtime hashing.

## Local API Policy Model

The Phase 11 draft local API policy is disabled-runtime and local-only:

- loopback-only binding required;
- remote bind rejected with `remote_bind_rejected`;
- authentication required, with unauthenticated requests rejected as `authentication_missing`;
- maximum request size: 1 MiB;
- oversized requests rejected as `request_too_large`;
- maximum request rate: 60 requests per minute;
- over-limit requests rejected as `rate_limit_exceeded`.

Allowed policy decisions do not start a server. They only prove that a later local API runtime would receive a request shape that passed the model's first security gate.

## Plugin SDK Policy Model

The Phase 11 draft plugin policy is also disabled-runtime:

- plugins are disabled by default;
- prototype policy supports SDK version 1 only;
- manifests must be signed;
- manifests must be reviewed;
- allowed prototype capabilities are `ReadSearchResults` and `ReadDiagnostics`;
- mutating index access and remote network access are not allowlisted;
- rejection reasons include `plugins_disabled`, `signature_missing`, `manifest_review_missing`, `unsupported_sdk_version`, and `capability_not_allowed`.

Allowed plugin policy decisions do not load plugin code. They only show that a manifest would pass the first policy gate for a later loader design.

## ACL-Aware Prototype Policy

The Phase 11 draft ACL model is a prototype policy only:

- it does not claim ACL correctness;
- it does not query OS ACLs;
- it fails closed when ACL state is missing;
- it denies explicitly denied identities with `identity_explicitly_denied`;
- it denies unknown identities with `identity_not_allowed`;
- it allows an identity only when the caller-supplied snapshot explicitly allows that identity.

The model exists to define fail-closed behavior and test shape. A later ACL-aware runtime must still provide real Windows identity/permission data, security review, and multi-identity integration tests before any user-facing correctness claim.

## Advanced Index Migration Planning

The Phase 11 draft migration planner is a decision model only:

- matching current/target schema versions use the existing advanced index;
- known contiguous migration steps produce a migration plan;
- missing migration steps require rebuild with `migration_step_missing`;
- advanced opt-in changes require rebuild with `advanced_opt_in_changed`;
- downgrades and invalid steps fail to rebuild-only decisions.

The planner does not read indexes, write indexes, execute migrations, or publish rebuilt generations.

## Current Limits

- No extractor process is started.
- No file content or properties are read.
- No hashing queue runtime is scheduled.
- No local HTTP server or remote API is exposed.
- No plugin code is loaded.
- No admin policy surface enables runtime behavior.
- No ACL-aware filtering correctness is claimed.
- No OS ACLs are read or evaluated.
- No advanced-index migration or rebuild runtime is executed.

## Verification

Focused tests cover:

- all V2 capabilities are represented by default-disabled gates;
- remote search is blocked without threat model review and explicit opt-in;
- reviewed plus explicitly opted-in content indexing is prototype-allowed but not runtime-enabled by default;
- admin policy summaries report blocked and prototype-allowed capability gates without enabling runtime behavior;
- property, content, and hash namespaces are separate from the V1 filename/path core.
- extractor worker policy is out-of-process, bounded by file size/time/memory/archive depth, allowlists text extensions, and rejects unsafe requests without starting runtime work.
- extraction queue behavior applies backpressure, bounded dispatch, cancellation, and failure isolation without starting runtime work.
- duplicate hashing queue behavior applies file/queue byte budgets, dispatch throttling, cancellation, failure isolation, and duplicate grouping without reading files or hashing content.
- local API policy behavior requires loopback-only binding, authentication, request-size limits, and rate limits without starting a server.
- plugin policy behavior rejects disabled, unsigned, unreviewed, unsupported-version, or disallowed-capability manifests without loading code.
- ACL prototype policy allows only explicitly allowed identities, denies explicit denials, and fails closed for missing ACL state or unknown identities without reading OS ACLs.
- advanced-index migration planning chooses existing, migrate, or rebuild decisions without executing migration/rebuild work.
