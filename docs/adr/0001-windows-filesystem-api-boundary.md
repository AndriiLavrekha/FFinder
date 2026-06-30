# ADR 0001: Windows Filesystem API Boundary

Status: accepted

Date: 2026-06-30

## Context

Phase 01 needs a live NTFS enumeration proof of concept before the project can build the production service and persistence layers. The proof of concept must use documented Windows APIs only, remain clean-room compliant, and keep the elevated CLI path disposable rather than treating it as the production privilege model.

The next implementation slice will need Windows FFI calls and raw output buffers. That introduces unsafe Rust risk even if the high-level behavior is read-only. The repository policy in [`../16_unsafe_code_policy.md`](../16_unsafe_code_policy.md) requires an ADR before unsafe boundary code is merged.

Primary Microsoft sources used for this decision:

- `GetLogicalDriveStringsW`: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getlogicaldrivestringsw
- `GetDriveTypeW`: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getdrivetypew
- `GetVolumeInformationW`: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationw
- `CreateFileW`: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew
- `DeviceIoControl`: https://learn.microsoft.com/en-us/windows/win32/api/ioapiset/nf-ioapiset-deviceiocontrol
- `FSCTL_QUERY_USN_JOURNAL`: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_query_usn_journal
- `FSCTL_ENUM_USN_DATA`: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_enum_usn_data
- `MFT_ENUM_DATA_V0`: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-mft_enum_data_v0
- `USN_JOURNAL_DATA_V0`: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-usn_journal_data_v0
- `USN_RECORD_V2`: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-usn_record_v2
- `USN_RECORD_V3`: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-usn_record_v3
- Walking change journal buffers: https://learn.microsoft.com/en-us/windows/win32/fileio/walking-a-buffer-of-change-journal-records

## Decision

For Phase 01, use a drive-letter NTFS proof of concept with this ordered API sequence:

1. Discover candidate roots with `GetLogicalDriveStringsW`.
2. Optionally classify candidates with `GetDriveTypeW` and skip remote, invalid, CD-ROM, and RAM-disk roots for the first POC unless explicitly requested.
3. Call `GetVolumeInformationW` on each root path with a trailing backslash, for example `C:\`, and continue only when the filesystem name is `NTFS`. Record `FILE_SUPPORTS_USN_JOURNAL` when available as a diagnostic signal, not as a replacement for the USN query.
4. Convert a drive root such as `C:\` to a volume handle path such as `\\.\C:`. Do not include a trailing backslash for the volume handle.
5. Open the volume with `CreateFileW` using `OPEN_EXISTING`, no inheritable handle, `GENERIC_READ`, and `FILE_SHARE_READ | FILE_SHARE_WRITE`. Do not request `GENERIC_WRITE` for the initial query/enumeration path, and do not call journal-creating, journal-deleting, marking, or write-oriented control codes in Phase 01.
6. Call `DeviceIoControl` with `FSCTL_QUERY_USN_JOURNAL` and parse `USN_JOURNAL_DATA_V0` into project-owned journal metadata.
7. Call `DeviceIoControl` with `FSCTL_ENUM_USN_DATA`, using `MFT_ENUM_DATA_V0`. Start with `StartFileReferenceNumber = 0`, `LowUsn = 0`, and `HighUsn = NextUsn` from the journal query so the POC has a bounded snapshot target.
8. For each enumeration response, treat the first returned 64-bit value as the next `StartFileReferenceNumber` for the following call, then parse the remaining bytes as USN records. Continue until the API reports completion or a mapped, documented failure.
9. Parse raw USN record buffers inside the Windows filesystem boundary and convert them immediately into project-owned safe model values before returning to the CLI or higher-level crates. The current safe `crates/winfs-usn` parser can be reused and extended, but raw handles, raw pointers, and borrowed OS buffers must not cross the boundary.
10. Build the Phase 01 parent/name table from project-owned file reference, parent reference, file name, attributes, reason, and USN fields. Path reconstruction receives only safe values.
11. Map Win32 failures into explicit project errors: access denied or privilege missing, unsupported filesystem, journal unavailable, sharing violation, buffer too small or more data, offline/not-ready volume, unsupported record version, and malformed record.

The initial unsafe boundary is a small Windows-only module or crate around volume discovery, handle ownership, `DeviceIoControl`, and raw-buffer walking. It must expose safe Rust functions that return owned values and close OS handles via RAII. Every unsafe block must document its invariants: valid NUL-terminated UTF-16 inputs, correct buffer sizes, handle validity, output byte counts, alignment checks, and record length/version validation.

Phase 01 remains an elevated CLI proof of concept. It is allowed to require administrative privileges while discovering the Windows API behavior, but this ADR does not decide the production privilege model.

## Consequences

- The next implementation slice has a documented sequence and can proceed without inventing API order in code.
- The POC is intentionally narrow: drive-letter volumes first, NTFS only, read-only query/enumeration behavior only.
- Volume GUID paths, mounted folders, ReFS-specific behavior, and the production service privilege boundary remain separate work.
- Unsafe code is allowed only inside the documented boundary and only after implementation adds safety comments and tests.
- USN record parsing stays defensive: use `RecordLength`, `MajorVersion`, `FileNameLength`, and `FileNameOffset` at runtime, never compile-time assumptions about a trailing file name.
- The MVP record-version decision is not fully closed by this ADR. `USN_RECORD_V2` is already scaffolded; `USN_RECORD_V3` is likely needed before broad Windows 10/11 confidence because Microsoft documents V3 records with 128-bit file identifiers and notes that range tracking causes NTFS to produce V3 records. `USN_RECORD_V4` can remain out of Phase 01 snapshot scope unless range-tracking behavior is explicitly tested.

## Alternatives Considered

- Full volume GUID discovery first, using `FindFirstVolumeW` and `GetVolumePathNamesForVolumeNameW`: more complete for mounted folders and volumes without drive letters, but it expands Phase 01 before the basic USN path is proven. Defer to a later slice.
- Use `FSCTL_READ_USN_JOURNAL` for the initial snapshot: useful for later replay and selective change reading, but `FSCTL_ENUM_USN_DATA` is the documented fit for enumerating MFT records between boundaries. Use `FSCTL_READ_USN_JOURNAL` in the journal replay phase.
- Recursive directory walking first: avoids volume handles but does not prove the USN enumeration model, file-reference identity, or journal checkpoint behavior needed by the project architecture.
- Introduce the production service now: premature. Phase 01 should discover API behavior and failure modes before hardening IPC, service identity, and install behavior.
- Request `GENERIC_READ | GENERIC_WRITE` on the volume handle because Microsoft examples often use it for journal samples: broader than needed for this read-only POC. Start with `GENERIC_READ`; if official documentation or local testing proves a specific control code requires write access, record a follow-up ADR or amendment before widening access.

## Validation

Before Windows API code is merged:

- Add focused tests for error mapping and safe parser behavior, including malformed record length, unsupported major version, invalid filename bounds, and buffer truncation.
- Run `scripts/verify-rust.ps1` or the equivalent workspace format, clippy, and test commands.
- Manually run the elevated CLI POC against at least one NTFS drive-letter volume and record:
  - discovered roots and skipped reasons;
  - NTFS detection result;
  - journal ID, `FirstUsn`, `NextUsn`, and `LowestValidUsn`;
  - count of parsed records by version;
  - first and final enumeration continuation values;
  - representative path reconstruction from owned parent/name data;
  - mapped errors for at least one unsupported or inaccessible candidate, if available.
- Confirm with `rg` that raw Windows handles, raw pointers, and raw OS buffers do not cross into CLI, GUI, index-store, or query crates.
