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

## Must Answer Before Phase 1

### Which exact Windows API sequence is used for initial NTFS enumeration?

Recommended default: document the `CreateFile` volume handle path, `FSCTL_QUERY_USN_JOURNAL`, and `FSCTL_ENUM_USN_DATA` sequence in a dedicated Windows indexing design before coding.

Owner: implementation lead.

### What USN record versions are supported in MVP?

Recommended default: support modern NTFS records needed on Windows 10/11; reject unknown record versions with diagnostics and fixture tests.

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
