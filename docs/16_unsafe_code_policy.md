# Unsafe Code Policy

Status: active baseline

FFinder will need Windows API calls that require unsafe Rust. Unsafe code must be isolated, reviewed, and justified.

## Rules

- New unsafe code requires an ADR before it is merged.
- Unsafe code belongs in narrow boundary crates, not in application orchestration, GUI, or CLI code.
- Every unsafe block must have a nearby safety comment explaining the invariants.
- Raw Windows structs must be converted into project-owned safe model types before crossing crate boundaries.
- Buffer length, alignment, record version, and pointer validity must be checked before parsing.
- Fuzz or fixture tests are required for binary parsers.

## Allowed Early Boundary

The expected first unsafe boundary is the future Windows filesystem API crate for volume handles, USN journal queries, and record enumeration. It must not expose raw pointers or borrowed OS buffers to higher-level crates.

## Review Checklist

- Is there a safe API alternative?
- Is the unsafe scope minimal?
- Are all preconditions documented?
- Are error paths explicit?
- Are malformed buffers covered by tests?
- Can a panic or malformed record cross into undefined behavior?

