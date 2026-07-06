# V2 Advanced Foundation

Status: Phase 11 foundation slice

This document records the first V2 advanced/enterprise boundary. It is a project-owned planning and gate model only; it does not enable content indexing, remote search, plugin loading, or ACL-aware runtime behavior.

## Implemented Boundary

Implemented in `crates/v2-advanced`:

- `AdvancedCapability`: property indexing, content indexing, sandboxed extractor workers, duplicate detection, local HTTP API, remote search, plugin SDK, and ACL-aware mode.
- `ThreatModelStatus`: `missing`, `draft`, and `reviewed`.
- `CapabilityGate`: default-disabled capability gates that require explicit opt-in and security review.
- `CapabilityGateDecision`: blocked or prototype-allowed decisions with stable blocker reasons.
- `AdvancedIndexSchema`: draft namespaces for property, content, and hash indexes that remain separate from the V1 filename/path namespace.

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

## Current Limits

- No extractor process is started.
- No file content or properties are read.
- No hashing queue is scheduled.
- No local HTTP server or remote API is exposed.
- No plugin code is loaded.
- No ACL-aware filtering correctness is claimed.

## Verification

Focused tests cover:

- all V2 capabilities are represented by default-disabled gates;
- remote search is blocked without threat model review and explicit opt-in;
- reviewed plus explicitly opted-in content indexing is prototype-allowed but not runtime-enabled by default;
- property, content, and hash namespaces are separate from the V1 filename/path core.
