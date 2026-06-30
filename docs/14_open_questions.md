# Open Questions

Status: active

Open questions are grouped by the phase where they must be answered. Do not start a phase while its blocking questions are still unresolved.

## Resolved Project Decisions

- Product name: FFinder.
- License: dual MIT/Apache-2.0.
- MVP GUI toolkit: `egui`/`eframe`.
- Distribution: GitHub repository plus GitHub Releases for Windows binaries.
- Release artifacts: portable ZIP, Windows installer, SHA-256 checksums, source-build instructions.
- Repository URL: `https://github.com/AndriiLavrekha/FFinder`.
- Phase 01 Windows API sequence: drive-letter NTFS POC using `GetLogicalDriveStringsW`, optional `GetDriveTypeW`, `GetVolumeInformationW`, `CreateFileW` on `\\.\X:`, `DeviceIoControl` with `FSCTL_QUERY_USN_JOURNAL`, and `FSCTL_ENUM_USN_DATA`; see [`implementation-phases/01-windows-api-sequence.md`](implementation-phases/01-windows-api-sequence.md) and [`adr/0001-windows-filesystem-api-boundary.md`](adr/0001-windows-filesystem-api-boundary.md).
- MVP USN parser versions: safe parser support includes `USN_RECORD_V2` and `USN_RECORD_V3`. V3 records use project-owned 16-byte `FILE_ID_128` identifiers. Unknown major versions remain rejected, and `USN_RECORD_V4` is deferred unless range-tracking behavior is deliberately tested.

## Must Answer Before Phase 1

### What USN record versions are supported in MVP?

Resolved: support `USN_RECORD_V2` and `USN_RECORD_V3` in the safe parser scaffold before the live POC. V3 minor versions are parsed through runtime `FileNameOffset` and `FileNameLength` rather than rejected solely for a nonzero minor version, matching Microsoft's compatibility guidance for minor version changes. Reject unknown major versions with diagnostics and fixture tests. Defer `USN_RECORD_V4` unless range-tracking behavior is deliberately tested.

Owner: implementation lead.

## Must Answer Before Phase 2

### What is the canonical data model for hard links?

Recommended default: separate path entries can reference the same `VolumeKey + FileKey`; UI may show each path independently.

Owner: implementation lead.

### How are reparse points and mounted folders represented?

Recommended default: index the reparse point itself, store its tag, and do not traverse by default during NTFS MVP.

Owner: implementation lead.

### What storage backend is authoritative?

Recommended default: custom snapshot segments and manifest pointer for MVP; revisit SQLite/RocksDB only after memory and query benchmarks.

Owner: implementation lead.

## Must Answer Before Phase 3

### What serialization format is used over named pipes?

Recommended default: versioned binary messages using `postcard`/`serde` for MVP; Cap'n Proto only if schema evolution needs justify it.

Owner: implementation lead.

### What named-pipe security descriptor is used?

Recommended default: allow authenticated local interactive users to query, restrict admin operations, and log privileged commands.

Owner: security lead.

## Must Answer Before Phase 4

### What are the provisional performance targets?

Recommended default:

- 1M entries: first page under 100 ms for common substring/ext queries on warm index.
- 5M entries: first page under 250 ms for common substring/ext queries on warm index.
- 10M entries: benchmark target only until measured on real hardware.

Owner: implementation lead.
