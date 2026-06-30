---
project: FFinder
updated: 2026-06-30
---

# Open Questions

## Phase 01 Windows API Boundary

- The exact Windows API sequence and unsafe boundary are resolved by `docs/adr/0001-windows-filesystem-api-boundary.md` and `docs/implementation-phases/01-windows-api-sequence.md`.
- The MVP parser-version decision is resolved for Phase 01: safe parser support includes `USN_RECORD_V2` and `USN_RECORD_V3`; `USN_RECORD_V4` is deferred until range-tracking behavior is deliberately tested.
- Resolved: read-only volume handle and `DeviceIoControl(FSCTL_QUERY_USN_JOURNAL)` journal-query boundary is implemented without widening into `FSCTL_ENUM_USN_DATA` enumeration.
- Next implementation question: how to enumerate with `FSCTL_ENUM_USN_DATA` while preserving the same owned-buffer boundary and snapshot `NextUsn` high-water mark.
