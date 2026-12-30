# FFinder Security Model

Status: pre-alpha security model

FFinder is a local Windows file metadata search project. The current MVP boundary is designed for trusted local preview use, not enterprise deployment.

## Local metadata visibility

Run the portable tray and clients as a standard Windows user. Any process under that account can search indexed metadata or manage roots. File permissions are not rechecked per result. Names can remain visible after permissions change until a scan replaces the data. Avoid elevation and do not add sensitive locations unless this scope is acceptable.

## IPC

Default clients use `ffinder-user-<Windows user SID>`. Windows restricts the local pipe to that SID and rejects remote clients. The client checks the pipe owner before sending requests. The server verifies the operating-system identity of the caller independently of the message. Watcher events originate inside the service. Shutdown requires the owner's SID.

This policy does not isolate applications within an account or protect against privileged administrators. The pipe check authenticates account ownership, not the executable. Settings inherit filesystem permissions under the user profile. Protect exported files and any explicit configuration paths separately.

Older machine services are outside this policy. No shared configuration is migrated or removed automatically.

## Updates And Distribution

Current private previews are unsigned portable ZIPs. A signed candidate requires an approved publisher certificate, a trusted timestamp and verification of the extracted executable. Every public artifact must include SHA-256 checksums.

Future public alpha requirements:

- verified signatures on the executable and any installer before public distribution;
- clear unsigned labels when signing is unavailable;
- release notes with known limitations;
- no telemetry unless a future decision explicitly approves it;
- no remote API enabled by default.

### Update notice

FFinder makes no network request unless the user turns on update checks or selects **Check now**. A check is one HTTPS request to the project's GitHub releases page, at most once a day automatically. It contains no file names, searches, version or identifiers. GitHub can see the IP address. Nothing is downloaded unless the user chooses to install, or turns on automatic installation separately. Updates must carry a valid signature from the project's offline key for that exact version. The choice is stored in `%LOCALAPPDATA%\FFinder\updates.txt`. See [ADR 0007](adr/0007-update-notice-and-release-signing.md).

## Local Profile Data

Phase 10 introduces project-owned local profile formats for optional search/run history, saved filters, bookmarks, and file-list export/import. Search and run history can reveal sensitive paths and search intent, so callers must preserve a clear history-disabled mode when wiring this model into automatic GUI persistence.

The default profile path policy is `%LOCALAPPDATA%\FFinder\profile.ffprofile`. Reporting that path does not create the file, read the file, or enable automatic history capture.

The GUI uses an absolute local application-data directory for automatic profile storage. Relative default profile locations are rejected on Windows. CLI profile commands and custom GUI profile operations use the selected path. Keep profile files in a private location.

Since 0.6.0, the profile also holds the paths of the last 200 files that the user opened with FFinder, so that they come first in later searches. The window sends them with a search to the service of the same account, which does not store them. **Settings → Opened files** turns this off and clears the list. The file is not encrypted.

The profile data model is local-only and does not grant index access. GUI and CLI clients must continue using service-side IPC authorization for search, rebuild, and administrative operations.

## File tools

File tools run in the window under the user's account, never in the background service. They read or change files only after an explicit action, refuse to overwrite and recheck each file's identity before a change. Collections, tags and recovery records are in `%LOCALAPPDATA%\FFinder\Tools`. They contain full paths and are not encrypted.

Documents, pictures, archives and shortcuts are parsed in a separate `extract-worker` process with low integrity, one process, a memory limit and a deadline. It cannot write to the user's normal files. It is not isolated from the network and can read what the account can read. See [ADR 0015](adr/0015-isolated-extraction-and-local-search.md).

## AI clients and the local API

`ffinder mcp` is a read-only server over standard input and output. It opens no port, starts only when a client runs it and does not start the background service. Without options, the client can search every indexed name and path. `--root` limits it to chosen folders. File contents, archive listings and tags each need a separate switch. FFinder's own data folders are always excluded.

FFinder does not control what the client does with the results. A client that uses an online model can send names, paths and text to its provider. Grant the smallest folder that works. See [ADR 0018](adr/0018-read-only-api-and-mcp-server.md).

## Persistent search data

The default cache is enabled only for the conventional local Windows profile location verified through the Known Folder API and a check for redirected directories. Other configuration locations must opt in. Settings discloses the actual directory. The cache inherits filesystem access protection. Opting in under a shared directory can grant other accounts access to snapshots. Check inherited permissions first. It is not encrypted by FFinder. Anyone able to read it can learn indexed names and paths. Drives where FFinder could not read every folder are saved too, with the names it could read. No file contents, queries, bookmarks or search history are stored in the snapshots.

The snapshot checksum detects accidental damage. It does not authenticate the writer. Restored rows are used without a full scan if the change journal covers the time since they were saved. Someone who can write to the cache directory could therefore show wrong names until the next full scan, at most about a day later. That person already has the rights of the account. Without a journal, a background scan replaces the restored rows. Disabling caching requests deletion of managed snapshots and keeps the disabled policy outside the cache directory. Clearing is ordinary filesystem deletion, with no promise of secure erasure or backup removal.

A blocked deletion can leave metadata on disk. A recorded clear or disable prevents restoration during cleanup. Individual invalidation markers prevent restoration of superseded snapshots. If Windows refuses both recording and deletion, an older snapshot may survive. Retry failed operations.

## Diagnostics

The combined diagnostics report and support bundle include configured paths and the client SID. Review them before sharing. Diagnostic bundles require explicit user action and must document what data is included before export.

## Shell Integration

The GUI passes absolute filesystem paths as arguments to the Windows Explorer executable in the Windows system root. It does not construct command strings. The optional Explorer context-menu extension remains unimplemented. See [ADR 0004](adr/0004-shell-integration-security.md).
