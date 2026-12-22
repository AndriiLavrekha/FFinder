# ADR 0003: Windows Folder Watcher Boundary

Status: accepted

Date: 2026-07-07

## Context

Remaining-work remediation for folder fallback needs a production Windows watcher adapter after the service-side `FolderRootWatchEvent` IPC contract and deterministic daemon watcher boundary. The adapter must call Windows directory notification APIs and parse `FILE_NOTIFY_INFORMATION` buffers, which introduces unsafe Rust. The repository unsafe-code policy requires an ADR before adding a new unsafe boundary.

Primary Microsoft sources used for this decision:

- `ReadDirectoryChangesW`: https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-readdirectorychangesw
- `FILE_NOTIFY_INFORMATION`: https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-file_notify_information
- `CreateFileW`: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew

## Decision

Add a Windows-only folder watcher adapter inside `crates/ffinder-daemon`. The public boundary is safe Rust:

- `WindowsFolderWatcherConfig` validates root id/path options and nonzero buffer size;
- `WindowsFolderWatcherRuntime::open` owns a private directory handle;
- `WindowsFolderWatcherRuntime::poll_once_result` calls `ReadDirectoryChangesW` synchronously and returns project-owned `FolderWatcherEvent` rows;
- `parse_file_notify_information` parses borrowed OS buffers into owned events and rejects malformed headers, offsets, name lengths, UTF-16 names, and unknown actions;
- live watcher smoke remains ignored/manual by default because it waits on real filesystem notifications.

The adapter uses documented Windows APIs only. It opens directory handles with `CreateFileW`, closes them with RAII `CloseHandle`, keeps raw handles and pointers private, and converts raw notification records before any data crosses the crate boundary.

## Consequences

- New unsafe code is allowed only in the Windows folder watcher module of `crates/ffinder-daemon`.
- Normal verification covers config validation, parser fixtures, malformed-buffer rejection, and deterministic watcher dispatch.
- Live `ReadDirectoryChangesW` smoke remains explicit and ignored by default.
- Service-host watcher loop hosting and live network/removable validation remain separate work.

## Validation

- Unit tests must cover action mapping, malformed `FILE_NOTIFY_INFORMATION` records, watcher config validation, and deterministic dispatch through `ServiceCore`.
- Live watcher tests must be `#[ignore]` unless they are proven reliable on the current machine.
- `scripts/verify-rust.ps1`, focused daemon tests, focused daemon clippy, and `rtk git diff --check` must pass before merging.

## 2026-12-21 amendment for startup and cancellation

The threaded host must finish registering its first directory read before returning to callers. Starting a worker thread alone lost the first create event in workspace verification. Use the existing Windows boundary with generated windows-sys bindings. Open each directory for overlapped I/O, submit one read at a time and notify startup after submission. Keep the aligned buffer and OVERLAPPED live in the worker until completion. The directory handle itself is the wait object because it has exactly one outstanding operation. On stop or wait error, cancel and drain before releasing memory. The public single-poll API still waits for its result.

References are [GetOverlappedResultEx](https://learn.microsoft.com/en-us/windows/win32/api/ioapiset/nf-ioapiset-getoverlappedresultex) and [CancelIoEx](https://learn.microsoft.com/en-us/windows/win32/api/ioapiset/nf-ioapiset-cancelioex). Repeat immediate-create and quiet shutdown tests before release.
