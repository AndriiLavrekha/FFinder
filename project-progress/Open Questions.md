---
project: FFinder
updated: 2026-07-01
---

# Open Questions

## Phase 01 Windows API Boundary

- The exact Windows API sequence and unsafe boundary are resolved by `docs/adr/0001-windows-filesystem-api-boundary.md` and `docs/implementation-phases/01-windows-api-sequence.md`.
- The MVP parser-version decision is resolved for Phase 01: safe parser support includes `USN_RECORD_V2` and `USN_RECORD_V3`; `USN_RECORD_V4` is deferred until range-tracking behavior is deliberately tested.
- Resolved: read-only volume handle and `DeviceIoControl(FSCTL_QUERY_USN_JOURNAL)` journal-query boundary is implemented without widening into `FSCTL_ENUM_USN_DATA` enumeration.
- Resolved: `FSCTL_ENUM_USN_DATA` now has a bounded one-batch owned-buffer boundary using `UsnJournalMetadata::snapshot_high_usn()` as the initial `HighUsn`.
- Next implementation question: how to wire the bounded enumeration batch into a CLI path and parent/name reconstruction flow without widening the Windows boundary.

## Phase 09 Packaging

- Blocked for full MSI acceptance: when should the project add a production Windows service executable and MSI/WiX installer project so install, upgrade, uninstall, and service-permission tests can become executable rather than preflight/documentation checks?
