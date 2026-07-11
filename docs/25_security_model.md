# FFinder Security Model

Status: pre-alpha security model

FFinder is a local Windows file metadata search project. The current MVP boundary is designed for trusted local preview use, not enterprise deployment.

## Local Metadata Visibility

Filenames and paths can reveal sensitive information. The MVP uses an explicit local system-wide metadata mode warning. Users should assume that local clients authorized to query the service can see indexed paths.

ACL-aware result filtering is not implemented in the MVP and must not be claimed for alpha releases.

## Privilege Boundary

Expected architecture:

- service performs privileged indexing work;
- CLI and GUI run as normal user clients;
- IPC captures local client identity;
- service-side authorization decides administrative operations;
- GUI and CLI do not bypass service authorization.

Current limitation: production Windows service installation and installer-managed service account behavior are not implemented.

## IPC

Implemented IPC protections include:

- protocol version negotiation;
- request size limits;
- structured errors;
- cancellation IDs;
- local Windows named-pipe transport tests;
- server-side client SID capture in the named-pipe adapter;
- explicit default pipe SDDL documented in the IPC contract, including object-owner access for foreground and dev-mode pipe hosts.

Deferred:

- production authorization policy;
- installer/service-account ACL hardening;
- multi-client worker pool;
- enterprise policy mode.

## Updates And Distribution

Current Phase 09 packages are unsigned portable preview artifacts unless release metadata says otherwise. Every public artifact must include SHA-256 checksums.

Future public alpha requirements:

- signed binaries and installer when practical;
- clear unsigned labels when signing is unavailable;
- release notes with known limitations;
- no telemetry unless a future decision explicitly approves it;
- no remote API enabled by default.

## Local Profile Data

Phase 10 introduces project-owned local profile formats for optional search/run history, saved filters, bookmarks, and file-list export/import. Search and run history can reveal sensitive paths and search intent, so callers must preserve a clear history-disabled mode when wiring this model into automatic GUI persistence.

The default profile path policy is `%LOCALAPPDATA%\FFinder\profile.ffprofile`. Reporting that path does not create the file, read the file, or enable automatic history capture.

The CLI profile commands and GUI profile controls write only to explicit user-provided profile paths. They are local file utilities and do not contact the service.

The profile data model is local-only and does not grant index access. GUI and CLI clients must continue using service-side IPC authorization for search, rebuild, and administrative operations.

## Diagnostics

Diagnostic output should avoid dumping full search result sets by default. Diagnostic bundles require explicit user action and must document what data is included before export.

## Shell Integration

Shell context menu or Explorer integration is not implemented. Future work is gated by proposed ADR [`adr/0004-shell-integration-security.md`](adr/0004-shell-integration-security.md), which requires out-of-process command handling, literal path argument passing, explicit user confirmation for mutations, and service-side authorization.
