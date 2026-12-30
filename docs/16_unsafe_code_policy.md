# Unsafe Code Policy

Status: active baseline

FFinder will need Windows API calls that require unsafe Rust. Unsafe code must be isolated, reviewed, and justified.

## Rules

- New unsafe code requires an ADR before it is merged.
- Unsafe code belongs in narrow boundary crates, not in application orchestration, GUI, or CLI code.
- Crates without unsafe code declare `#![forbid(unsafe_code)]`.
- Every unsafe block must have a nearby safety comment explaining the invariants.
- Raw Windows structs must be converted into project-owned safe model types before crossing crate boundaries.
- Buffer length, alignment, record version, and pointer validity must be checked before parsing.
- Fuzz or fixture tests are required for binary parsers.

## Allowed Boundaries

- Named pipe security checks in [ffinder-ipc](adr/0006-private-pipe-ownership.md) keep Windows handles and descriptors inside the transport, including client-side server process continuity checks (`GetNamedPipeServerProcessId` / `GetProcessTimes`) added in [adr/0015-isolated-extraction-and-local-search.md](adr/0015-isolated-extraction-and-local-search.md).

- Windows filesystem API crate for volume handles, USN journal queries, and record enumeration, governed by [`adr/0001-windows-filesystem-api-boundary.md`](adr/0001-windows-filesystem-api-boundary.md) and [`adr/0009-change-journal-without-administrator-rights.md`](adr/0009-change-journal-without-administrator-rights.md). It must not expose raw pointers or borrowed OS buffers to higher-level crates.
- Windows Service Control Manager adapter in `crates/ffinder-service-host`, governed by [`adr/0002-windows-service-control-manager-boundary.md`](adr/0002-windows-service-control-manager-boundary.md). It must not expose raw SCM/service handles or raw pointers to higher-level crates, and live service mutation tests must be ignored/manual.
- Windows folder watcher adapter in `crates/ffinder-daemon`, governed by [`adr/0003-windows-folder-watcher-boundary.md`](adr/0003-windows-folder-watcher-boundary.md). It must not expose raw directory handles, raw pointers, or borrowed notification buffers to higher-level crates.
- File actions of the window in `crates/ffinder-app/src/file_actions.rs`, governed by [`adr/0012-file-actions-boundary.md`](adr/0012-file-actions-boundary.md). They must never delete a file permanently. Pictures for a preview and file numbers for the duplicate search follow [`adr/0013-reading-file-contents-on-request.md`](adr/0013-reading-file-contents-on-request.md).
- Restricted extraction worker boundary in `crates/ffinder-app/src/extract.rs`, governed by [`adr/0015-isolated-extraction-and-local-search.md`](adr/0015-isolated-extraction-and-local-search.md). Launches `ffinder.exe extract-worker` under a Low-IL (`S-1-16-4096`) `DISABLE_MAX_PRIVILEGE` restricted token, Job Object (1 active process, 128 MiB memory, kill-on-close, UI limits), explicit 3-handle allowlist (`[child_in, child_out, nul_err]`), minimal environment, and 5 s per-document deadline (with `TerminateJobObject` + `TerminateProcess` fallback and bounded reaping). No paths, queries, or document bytes cross the command line. (`WRITE_RESTRICTED` with `S-1-5-12` fails `user32.dll` startup `0xc0000142` in the unified binary; Low IL blocks writes/IPC to Medium-integrity objects, not user-readable file reads or outbound network.)

## Review Checklist

- Is there a safe API alternative?
- Is the unsafe scope minimal?
- Are all preconditions documented?
- Are error paths explicit?
- Are malformed buffers covered by tests?
- Can a panic or malformed record cross into undefined behavior?
