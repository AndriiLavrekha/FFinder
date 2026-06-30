---
project: FFinder
updated: 2026-06-30
---

# Open Questions

## Phase 01 Windows API Boundary

- The exact Windows API sequence and unsafe boundary are resolved by `docs/adr/0001-windows-filesystem-api-boundary.md` and `docs/implementation-phases/01-windows-api-sequence.md`.
- The current safe scaffold does not resolve supported USN record versions for the MVP beyond the tested USN_RECORD_V2 parser surface. USN_RECORD_V3 should be evaluated before broad live POC confidence.
