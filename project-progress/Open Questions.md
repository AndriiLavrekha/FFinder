---
project: FFinder
updated: 2026-06-30
---

# Open Questions

## Phase 01 Windows API Boundary

- The exact Windows API sequence for live volume discovery and USN enumeration remains unresolved before unsafe Windows boundary code is added.
- The current safe scaffold does not resolve supported USN record versions for the MVP beyond the tested USN_RECORD_V2 parser surface.
