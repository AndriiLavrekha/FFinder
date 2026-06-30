---
project: FFinder
updated: 2026-06-30
---

# Open Questions

## Phase 01 Windows API Boundary

- The exact Windows API sequence and unsafe boundary are resolved by `docs/adr/0001-windows-filesystem-api-boundary.md` and `docs/implementation-phases/01-windows-api-sequence.md`.
- The MVP parser-version decision is resolved for Phase 01: safe parser support includes `USN_RECORD_V2` and `USN_RECORD_V3`; `USN_RECORD_V4` is deferred until range-tracking behavior is deliberately tested.
- Current implementation slice intentionally stops after drive-letter discovery and filesystem detection. The next open implementation question is how to expose the subsequent read-only volume handle and `DeviceIoControl` journal-query boundary without widening this slice.
