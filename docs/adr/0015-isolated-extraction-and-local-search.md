# ADR 0015 · Isolated extraction worker and local search clauses

Status: accepted for 0.8.0 milestone B, 2026-12-30.

Related: [ADR 0006](0006-private-pipe-ownership.md) (private pipe ownership), [ADR 0012](0012-file-actions-boundary.md) (file actions boundary), [ADR 0013](0013-reading-file-contents-on-request.md) (reading file contents on request), [ADR 0014](0014-local-file-tools.md) (local file tools), [V2 capability promotion](../superpowers/plans/2026-12-30-v2-content-extraction-promotion.md).

## Context

Milestone B adds three capabilities while keeping the indexing service metadata-only, IPC protocol version 9 unchanged, and the 0.7.0 profile format readable:

1. **B1**: Local query clauses (`tag:` and `content:`) stripped before IPC, plus multi-page candidate enumeration that detects service restarts reusing a snapshot generation.
2. **B2**: A local user-owned tag catalog with identity-verified bindings and ID-bound tagged smart folders.
3. **B3**: On-demand literal content scanning across reviewed plain-text and supported document files (PDF, DOCX, PPTX, XLSX, ODF) without parsing untrusted documents inside the interactive UI process or giving a worker arbitrary filesystem or network access.

## Decision

### 1. Server process continuity check (B1, amends ADR 0006)

- `crates/ipc` adds `ServerIdentity { pid: u32, start_time: u64 }` and `NamedPipeTransport::send_request_with_server_identity`, keeping `send_request` and the IPC 9 wire format unchanged.
- On the connected client pipe handle (already owner-verified under ADR 0006), the IPC boundary calls `GetNamedPipeServerProcessId`, `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, ...)`, and `GetProcessTimes`, converting the result into `ServerIdentity` before closing the process handle.
- Multi-page candidate collectors treat a changed `(pid, start_time)` or missing server identity as uncertain continuity and refuse to authorize whole-query mutations.

### 2. Independent tag catalog (B2)

- Tags, bindings, and ID-bound tagged smart folders live in `%LOCALAPPDATA%\FFinder\Tools\tags` guarded by `tags.lock` under `TrustedStore` (ADR 0014).
- Format magic is `FFTAG\0\x01`, capped at 16 MiB, with `instance: u128`, `revision: u64`, tag records (name up to 128 UTF-8 bytes, case-insensitive uniqueness, optional color), identity-required bindings (`volume`, `file_id`, `created`, `directory`), and smart folders referencing stable tag IDs.
- The 0.7.0 `profile.ffprofile` schema stays unchanged. `content:` terms are never persisted in either store, smart folders, recent queries, or logs.

### 3. Narrow unsafe boundary: restricted extraction worker (B3)

- Add `crates/ffinder-app/src/extract.rs` and `AppRole::Worker` dispatched via `ffinder.exe extract-worker`.
- The GUI keeps `#![forbid(unsafe_code)]`. All process-isolation, Job Object, restricted-token, and anonymous-pipe unsafe calls live exclusively inside `extract.rs`.
- **No arguments, no paths, no queries, no inherited unrelated handles**:
  - No filenames, query strings, or document bytes ever appear on command lines.
  - Parent launches the child with `CREATE_SUSPENDED | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT` and `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` containing only three handles: child stdin read end, child stdout write end, and an inheritable `\\.\NUL` stderr handle.
  - Child inherits an empty/minimal environment block (`SystemRoot` / `WINDIR` only) and a read-only system working directory (`%SystemRoot%\System32` or fallback).
- **Confinement**:
  - Restricted primary token created with `CreateRestrictedToken(..., DISABLE_MAX_PRIVILEGE, ...)` and lowered to **Low Mandatory Integrity Level (`S-1-16-4096`)** via `SetTokenInformation(TokenIntegrityLevel, ...)`, launched via `CreateProcessAsUserW` (failing closed if restricted launch fails — never downgrading to an unrestricted child or in-process parsing).
  - *Documented limitation*: `WRITE_RESTRICTED` with `S-1-5-12` fails process startup (`0xc0000142`) because `ffinder.exe` links `user32.dll` through `eframe`/`wgpu`; Low IL blocks writes and named-pipe/IPC connections to Medium-integrity user objects, FFinder data, and processes, but does not by itself enforce AppContainer/WFP network blocking or deny read access to user-readable files. Full AppContainer/LPAC isolation via a separate minimal worker binary remains a future hardening step.
  - Assigned to a Windows Job Object before resuming the primary thread with:
    - `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`
    - `JOB_OBJECT_LIMIT_ACTIVE_PROCESS` = `1`
    - `JOB_OBJECT_LIMIT_PROCESS_MEMORY` = `128 MiB` (`128 * 1024 * 1024`)
    - `JOB_OBJECT_UILIMIT_ALL` (clipboard, desktop, display, exit, handles, read/write clipboard, system parameters)
  - The worker verifies `GetFileType(stdin) == FILE_TYPE_PIPE` and `GetFileType(stdout) == FILE_TYPE_PIPE` before reading any bytes and fails closed otherwise.
  - The worker performs **zero filesystem opens and zero network operations** for document requests: the host verifies the input via `checked::item`, holds the verified handle, checks `FileStamp` before and after, and streams the bounded bytes (<= 8 MiB for document extraction) over the private stdin pipe.
- **Time, memory, and framing limits**:
  - Per-document wall-clock deadline: **5 s** (enforced by parent watchdog calling `TerminateJobObject` with `TerminateProcess` fallback, dropping the Job Object, and reaping with a bounded `WaitForSingleObject(5000)` before joining pipe I/O threads).
  - Per-worker memory limit: **128 MiB** via Job Object.
  - Length-prefixed bounded binary frames (`[u32 le len][payload]`) validated before allocation against explicit per-message ceilings.
  - Worker returns structured status (`Ok`, `Encrypted`, `Malformed`, `Unsupported`, `TooLarge`, `Empty`), `part_label`, `complete`, `excerpt_truncated`, and extracted text (<= 1 MiB expanded, <= 64 KiB excerpt).
  - Presentation headings are stripped before matching so literal content search never produces false hits on headings like `"First slide"` or `"PDF text excerpt"`.
  - If isolation setup fails, the host skips the document and reports why; it never parses untrusted documents in-process as fallback.

## Alternatives considered

- **In-process PDF/Office parsing during content scans**: rejected because malformed documents could crash or exploit the interactive window holding user clipboard/file-action authority.
- **Passing file paths to the worker on the command line**: rejected because command lines are observable by same-user/system inspection and re-opening by path introduces TOCTOU races.
- **Changing IPC to version 10 for server PID**: rejected to preserve IPC 9 compatibility; `GetNamedPipeServerProcessId` gives the continuity signal locally on the verified pipe handle.

## Consequences

- `crates/ffinder-app/Cargo.toml` enables `Win32_System_JobObjects`, `Win32_System_Console`, and `Win32_System_Pipes` (plus token/startupinfo features in `Win32_Security` / `Win32_System_Threading`) and reuses `flate2`, `quick-xml`, and `zip` (already present in `Cargo.lock`).
- Worker framing is designed to be extensible for later Milestone C isolated decoders (passive `.lnk` parsing, bounded image fingerprinting, streaming ZIP parsing/integrity/extraction).
- Unit and integration tests must exercise direct-launch fail-closed behavior, malformed/encrypted/oversized/stalled documents, cancellation, memory/deadline enforcement, and absence of persisted private strings.
