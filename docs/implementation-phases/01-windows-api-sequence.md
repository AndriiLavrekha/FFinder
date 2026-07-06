# Phase 01 Windows API Sequence

Status: accepted Phase 01 design note

Related ADR: [`../adr/0001-windows-filesystem-api-boundary.md`](../adr/0001-windows-filesystem-api-boundary.md)

## Purpose

Define the exact Windows API sequence for the Phase 01 NTFS enumeration proof of concept before adding Windows API calls or unsafe Rust.

This note is implementation guidance only. It does not add Windows API code, it does not define the production service privilege model, and it does not make compatibility claims with proprietary tools.

## Recommended Phase 01 Path

Use a disposable elevated CLI POC that enumerates drive-letter NTFS volumes with documented Microsoft APIs:

1. Discover logical drive roots.
2. Filter obvious non-local candidates.
3. Confirm NTFS with volume information.
4. Open a read-only volume handle.
5. Query USN journal metadata.
6. Enumerate MFT/USN records with a bounded high USN.
7. Parse raw records inside the Windows boundary.
8. Hand project-owned safe records to the parent/name table.
9. Map Windows errors into stable project errors.

## Ordered API Steps

### 1. Volume Discovery

Call `GetLogicalDriveStringsW` to receive the null-separated list of valid drive roots, such as `C:\`.

Source: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getlogicaldrivestringsw

For the first POC, process drive-letter roots only. Mounted folders and volumes without drive letters are deferred to a later volume-discovery slice.

### 2. Candidate Classification

Call `GetDriveTypeW` with each root path, including the trailing backslash required by the API.

Source: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getdrivetypew

Recommended first-pass behavior:

- `DRIVE_FIXED`: candidate.
- `DRIVE_REMOVABLE`: candidate only when explicitly requested.
- `DRIVE_REMOTE`, `DRIVE_CDROM`, `DRIVE_RAMDISK`, `DRIVE_NO_ROOT_DIR`, `DRIVE_UNKNOWN`: skip with a diagnostic.

This classification is only a filter. Filesystem detection still comes from `GetVolumeInformationW`.

### 3. Filesystem Detection

Call `GetVolumeInformationW` with the root path, for example `C:\`.

Source: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationw

Use the returned filesystem name to continue only for `NTFS` during Phase 01. Capture these values for later model and parser limits:

- volume serial number;
- maximum component length;
- filesystem flags;
- filesystem name.

Record `FILE_SUPPORTS_USN_JOURNAL` when present. Treat it as diagnostic support; still call `FSCTL_QUERY_USN_JOURNAL` to learn whether the journal is currently available.

Current implementation state: `crates/winfs-usn` exposes safe owned APIs for drive-letter discovery, drive-type classification, filesystem metadata detection, fixed-drive NTFS candidate filtering, read-only volume-handle path conversion/opening, `FSCTL_QUERY_USN_JOURNAL` metadata querying, and one bounded `FSCTL_ENUM_USN_DATA` enumeration batch.

### 4. Volume Handle Path

Convert the root path to a volume handle path:

- `C:\` becomes `\\.\C:`.
- Do not pass `\\.\C:\` when opening the volume handle; Microsoft documents that form as opening the filesystem of the volume.

Open with `CreateFileW`.

Source: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew

Recommended Phase 01 parameters:

- `lpFileName`: `\\.\X:` for the drive letter being scanned.
- `dwDesiredAccess`: `GENERIC_READ`.
- `dwShareMode`: `FILE_SHARE_READ | FILE_SHARE_WRITE`.
- `lpSecurityAttributes`: `NULL`.
- `dwCreationDisposition`: `OPEN_EXISTING`.
- `dwFlagsAndAttributes`: `FILE_ATTRIBUTE_NORMAL` for the first synchronous POC.
- `hTemplateFile`: `NULL`.

Do not request `GENERIC_WRITE` unless a later, documented finding proves it is required for the chosen read-only control code. Do not use journal create/delete/mark operations in this phase.

### 5. DeviceIoControl Boundary

Call `DeviceIoControl` only inside the Windows filesystem boundary.

Source: https://learn.microsoft.com/en-us/windows/win32/api/ioapiset/nf-ioapiset-deviceiocontrol

Boundary requirements:

- Own the volume handle with RAII.
- Allocate output buffers as owned Rust buffers.
- Pass correct byte lengths.
- Read `lpBytesReturned` before walking returned bytes.
- Convert `GetLastError` values into project errors.
- Do not expose raw pointers, raw handles, or borrowed OS buffers above the boundary.

The initial POC should use synchronous calls. Overlapped I/O can be revisited after the basic sequence is verified.

### 6. USN Journal Query

Call `DeviceIoControl` with `FSCTL_QUERY_USN_JOURNAL`.

Sources:

- https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_query_usn_journal
- https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-usn_journal_data_v0

Expected output for Phase 01 is `USN_JOURNAL_DATA_V0`. Convert it to owned metadata:

- journal ID;
- first USN;
- next USN;
- lowest valid USN;
- max USN;
- maximum size;
- allocation delta.

Use `NextUsn` as the `HighUsn` boundary for the initial enumeration snapshot. If `LowestValidUsn` indicates a discontinuity relative to later checkpoints, record that as a dirty-volume condition in later phases.

Current implementation state: `USN_JOURNAL_DATA_V0` is converted into owned `UsnJournalMetadata`, and `NextUsn` is exposed as the snapshot high-USN boundary used by the initial enumeration options.

### 7. USN Enumeration

Call `DeviceIoControl` with `FSCTL_ENUM_USN_DATA`.

Sources:

- https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_enum_usn_data
- https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-mft_enum_data_v0
- https://learn.microsoft.com/en-us/windows/win32/fileio/walking-a-buffer-of-change-journal-records

Input for the first call:

- `StartFileReferenceNumber = 0`
- `LowUsn = 0`
- `HighUsn = journal.NextUsn`

For each successful response:

1. Require at least eight returned bytes for the continuation value.
2. Read the first returned 64-bit value as the next `StartFileReferenceNumber`.
3. Walk the remaining bytes as variable-length USN records.
4. Advance by each record's `RecordLength`.
5. Stop when the control code indicates enumeration completion or a mapped failure that means completion on the local API surface.

If `DeviceIoControl` reports `ERROR_MORE_DATA` with usable bytes, process the returned records and retry from the returned continuation value. If it reports an insufficient buffer condition before any record can be read, grow the buffer up to a documented cap and retry.

Current implementation state: `crates/winfs-usn` provides an owned `UsnEnumerationOptions::initial(&journal)` with `StartFileReferenceNumber = 0`, `LowUsn = 0`, and `HighUsn = journal.snapshot_high_usn()`. `enumerate_usn_data_batch` performs one synchronous bounded call and returns an owned `UsnEnumerationBatch` containing the continuation file reference, parsed V2/V3 records, and a `has_more_data` flag when `ERROR_MORE_DATA` returned usable bytes. The CLI command, repeated streaming loop, and parent/name table handoff remain the next integration slice.

### 8. Parsing Boundary

Raw records must be parsed in the Windows filesystem boundary or in the existing safe parser crate before data crosses to higher layers.

Sources:

- `USN_RECORD_V2`: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-usn_record_v2
- `USN_RECORD_V3`: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-usn_record_v3
- `USN_RECORD_V4`: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-usn_record_v4

Parser requirements:

- Validate that `RecordLength` fits inside the returned buffer.
- Validate 64-bit record alignment where applicable.
- Branch on `MajorVersion`.
- Reject unsupported major versions with diagnostics.
- Use runtime `FileNameOffset` and `FileNameLength`; do not assume a trailing NUL.
- Validate UTF-16 conversion and filename bounds.
- Convert file references, parent references, USN, timestamp, reason, source info, security ID, attributes, and filename to project-owned values.

Current state: `USN_RECORD_V2` and `USN_RECORD_V3` parsing exists in safe Rust and is reused by the enumeration response walker. V3 records are converted to project-owned 16-byte `FILE_ID_128` file keys without exposing Win32 structs. The parser accepts V3 minor-version changes by using runtime offsets for the filename fields. `USN_RECORD_V4` is deferred unless range-tracking behavior is explicitly tested.

### 9. Parent/Name Table Handoff

The enumeration boundary returns safe records to the parent/name table builder.

The table builder should receive:

- volume identity from the current POC volume candidate;
- file reference key;
- parent file reference key;
- filename;
- file attributes;
- reason flags;
- USN and timestamp where useful for diagnostics.

The table builder must not depend on Win32 structs. It should be testable with synthetic safe records.

### 10. Error Mapping

Map Windows failures to stable project categories:

- `AccessDenied`: volume handle or control code denied; likely elevation or privilege issue.
- `SharingViolation`: incompatible open/share state.
- `UnsupportedFilesystem`: filesystem is not NTFS in Phase 01.
- `JournalUnavailable`: USN journal query/enumeration is unavailable or not active.
- `BufferTooSmall`: output buffer cannot hold required metadata or a record header.
- `MoreData`: usable partial output with a continuation value.
- `OfflineOrNotReady`: root or media exists but cannot currently be queried.
- `MalformedRecord`: returned bytes fail record length, alignment, bounds, or UTF-16 validation.
- `UnsupportedRecordVersion`: record major version is not implemented.
- `UnexpectedWin32`: preserve the raw error code for diagnostics without leaking raw API details through higher-level contracts.

## Deferred Work

- The next implementation slice should add CLI/path reconstruction integration on top of the bounded `FSCTL_ENUM_USN_DATA` batch boundary.
- Full volume GUID enumeration with `FindFirstVolumeW`, `FindNextVolumeW`, and `GetVolumePathNamesForVolumeNameW`.
- Mounted-folder identity and duplicate mount-point handling.
- ReFS live indexing behavior and manual smoke verification. Phase 10 now classifies ReFS USN-capable volumes as 128-bit identity candidates before journal work.
- `FSCTL_READ_USN_JOURNAL` replay and catch-up after the initial snapshot.
- Production service privilege model and IPC hardening.
- Asynchronous or overlapped enumeration.

Relevant Microsoft references for deferred volume discovery:

- https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-findfirstvolumew
- https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumepathnamesforvolumenamew

## Validation Checklist

Before merging Windows API code:

- Unit tests cover parser bounds, unsupported versions, malformed records, and error mapping.
- Integration or manual elevated test runs against a real NTFS drive-letter volume.
- The POC logs counts and diagnostics without logging full real-user paths by default.
- `rg` confirms raw Windows types do not cross the boundary.
- `scripts/verify-rust.ps1` passes on this machine.
