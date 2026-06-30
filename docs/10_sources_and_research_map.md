# Sources and Research Map

Status: [Public-source research map]

This file lists public documentation and research areas that should be verified during the next design pass. It is not a legal opinion.

## Voidtools public documentation to review for feature discovery only

Use these only to understand public feature categories. Do not copy wording, assets, UI, private formats, or private protocols.

- Everything home/support: https://www.voidtools.com/
- Downloads/version page: https://www.voidtools.com/support/everything/
- FAQ: https://www.voidtools.com/faq/
- Indexes: https://www.voidtools.com/support/everything/indexes/
- Database: https://www.voidtools.com/support/everything/db/
- Search syntax: https://www.voidtools.com/support/everything/search_syntax/
- Properties: https://www.voidtools.com/support/everything/properties/
- Run history: https://www.voidtools.com/support/everything/run_history/
- Folder indexing: https://www.voidtools.com/support/everything/folder_indexing/
- Command-line interface: https://www.voidtools.com/support/everything/command_line_interface/
- SDK: https://www.voidtools.com/support/everything/sdk/
- HTTP server: https://www.voidtools.com/support/everything/http/
- ETP/FTP: https://www.voidtools.com/support/everything/etp/
- Everything Server: https://www.voidtools.com/support/everything/everything_server/
- Plugins: https://www.voidtools.com/support/everything/plugins/
- Previous versions/security notes: https://www.voidtools.com/support/everything/previous_versions/

## Microsoft Windows filesystem/API documentation

- GetLogicalDriveStringsW: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getlogicaldrivestringsw
- GetDriveTypeW: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getdrivetypew
- GetVolumeInformationW: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationw
- CreateFileW: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew
- DeviceIoControl: https://learn.microsoft.com/en-us/windows/win32/api/ioapiset/nf-ioapiset-deviceiocontrol
- FSCTL_QUERY_USN_JOURNAL: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_query_usn_journal
- FSCTL_ENUM_USN_DATA: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_enum_usn_data
- FSCTL_READ_USN_JOURNAL: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_read_usn_journal
- MFT_ENUM_DATA_V0: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-mft_enum_data_v0
- USN_JOURNAL_DATA_V0: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-usn_journal_data_v0
- USN_RECORD_V2: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-usn_record_v2
- USN_RECORD_V3: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-usn_record_v3
- USN_RECORD_V4: https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-usn_record_v4
- Walking a buffer of change journal records: https://learn.microsoft.com/en-us/windows/win32/fileio/walking-a-buffer-of-change-journal-records
- FindFirstVolumeW: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-findfirstvolumew
- GetVolumePathNamesForVolumeNameW: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumepathnamesforvolumenamew
- USN journal command overview: https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/fsutil-usn
- READ_USN_JOURNAL_DATA: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/ns-ntifs-read_usn_journal_data_v0
- ReadDirectoryChangesW: https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-readdirectorychangesw
- Windows Property System: https://learn.microsoft.com/en-us/windows/win32/properties/property-system-overview
- IFilter/about Windows Search filters: https://learn.microsoft.com/en-us/windows/win32/search/-search-ifilter-about
- Rust for Windows: https://learn.microsoft.com/en-us/windows/dev-environment/rust/rust-for-windows

## Rust ecosystem research areas

- `windows` crate / Rust for Windows.
- `windows-sys` crate.
- `clap` for CLI.
- `tracing` for structured logs.
- `tantivy` for optional content full-text index: https://docs.rs/tantivy/
- SQLite FTS5 trigram tokenizer for research comparison: https://sqlite.org/fts5.html
- RocksDB Rust bindings if evaluating LSM store.
- Roaring bitmap crates.
- memmap crates.
- Parser libraries: chumsky, pest, nom, winnow.
- UI options: Slint, egui, Tauri, native Win32/WinUI.

## Research questions for next iteration

### Filesystem and indexing

1. What follow-up volume GUID and mounted-folder discovery sequence is needed after the drive-letter Phase 01 POC?
2. Which USN record versions must be supported for modern Windows 10/11?
3. What is the best way to detect ReFS and handle 128-bit file IDs?
4. How often do USN journals reset or become unusable in real workstations?
5. What is the correct behavior for mounted folders and multiple mount points?
6. How should hard links be represented?
7. How should symlinks, junctions, and reparse points be represented?

### Store and memory

1. Is custom snapshot storage better than SQLite/RocksDB for MVP?
2. What is the measured memory cost per item with the proposed columnar model?
3. How large does a trigram index become for 1M/5M/10M paths?
4. Should normalized names be stored fully or generated lazily?
5. What timestamp encoding gives good precision and compactness?

### Query engine

1. What candidate strategy works best for one- and two-character queries?
2. Which fields need fast sort indexes in V1?
3. How should regex queries be safely bounded?
4. How should query cancellation propagate through sorting?
5. Should ranking be purely deterministic or history-aware by default?

### Security

1. What is the acceptable default for metadata visibility on multi-user Windows machines?
2. How expensive is query-time ACL filtering at scale?
3. Can directory-level ACL caching provide acceptable performance?
4. What named pipe ACL configuration is safest for local clients?
5. How should remote API auth be configured without making setup painful?

### UI/UX

1. Which Rust UI toolkit gives the best tradeoff between Windows feel and development speed?
2. How should query diagnostics appear without cluttering the search box?
3. What columns should be visible by default?
4. How should offline volume results be displayed?
5. How should stale network folder results be displayed?

### Legal/product

1. What project name has low trademark/confusion risk?
2. What UI layout is familiar but visually distinct?
3. Which compatibility claims are safe?
4. Should the project mention Everything only in an independent comparison page?
5. What contribution policy reduces contamination risk from reverse-engineered behavior?
