# Folder Indexing Fallback Reference

Status: Phase 08 MVP contract complete

Folder indexing fallback supports configured non-journal roots through an explicit recursive scan path. It is not as fresh as NTFS journal-backed indexing and must be presented as stale or offline when watcher/reconciliation guarantees are not available.

## Current Scope

Implemented in the first Phase 08 checkpoint:

- folder root identity and configuration model;
- project-owned `ffinder-folder-roots-v1` text config store model with add/remove/list and duplicate-id rejection;
- simple include/exclude rules;
- bounded recursive scan with cancellation checks;
- offline root reporting without treating offline as a fatal scan error;
- scanned entries converted into `SearchDocument` rows tagged with a folder-root source;
- source-aware search result rows through query, IPC, CLI JSON/CSV, and GUI result state;
- IPC `FolderRoots` request/response for folder root state;
- IPC `FolderRootAdd`/`FolderRootRemove` request contracts with in-memory and file-backed service-core mutation responses;
- IPC `FolderRootRebuild` request contract for explicit recursive rescan into the service search generation;
- IPC `FolderRootWatchEvent` request contract that lets a watcher host mark roots stale/offline without changing indexed rows;
- IPC `FolderRootReconcile` request contract that rescans one configured root and replaces that root's indexed rows after missed or coalesced watcher events;
- deterministic daemon-side folder watcher runtime boundary that polls watcher events and dispatches them through the existing `ServiceCore` IPC request path;
- Windows `ReadDirectoryChangesW` folder watcher adapter boundary with tested `FILE_NOTIFY_INFORMATION` parsing and ignored live smoke;
- deterministic daemon-side reconciliation scheduler boundary with fake-time due-root selection, per-tick limits, and forced reconciliation dispatch through `ServiceCore`;
- bounded service-host folder runtime tick hook that can run injected watcher and scheduler runtimes before serving named-pipe requests through the existing IPC transport;
- CLI `ffinder folders` list/add/remove/rebuild commands over negotiated IPC;
- GUI settings/diagnostics state for folder roots.

## Drive setup

The graphical setup sends a single FolderSetup request (protocol 4, tag 14) containing up to 64 new locations and 128 shared exclusion rules. The service validates the batch and persists it in one atomic configuration replacement before scheduling scans. Use the same preview for both ends. Older services cannot process this request. The legacy single-folder command remains available.

Windows exclusions use lowercase matching. An unreadable child directory or missing metadata produces partial coverage while readable siblings remain searchable. A partial traversal is saved for restarts too, marked as partial. A root has a maximum of 20,000,000 entries and depth 64. All roots share an estimated 768 MiB index budget. A drive can exhaust this budget before another finishes. A selected drive does not guarantee complete coverage.

## Rules

The first rule model is intentionally small and project-owned:

- `prefix`: matches a relative path prefix under the configured root.
- `suffix`: matches a relative path suffix.
- `contains`: matches text anywhere in the relative path.
- `name`: matches the final file or directory name.

Rules reject empty values, NUL bytes, absolute paths, and parent-directory traversal. Exclude rules run before entries are indexed.

## Freshness

Folder roots currently report one of:

- `fresh`: reserved for roots with a future reliable watcher/reconciliation state.
- `stale`: recursive scan state or a root whose watcher guarantees are insufficient.
- `offline`: root path is unavailable or not a directory.

The MVP must not claim real-time freshness for folder fallback roots.

## CLI

```powershell
ffinder folders [--output human|json|csv]
ffinder folders add <id> <path> [--output human|json|csv]
ffinder folders remove <id> [--output human|json|csv]
ffinder folders rebuild <id> --force [--output human|json|csv]
```

Root management commands go through the service IPC boundary and do not edit the config store directly. ServiceCore supports both in-memory roots for tests/dev hosts and file-backed mutation through the project-owned `ffinder-folder-roots-v1` config text. Newly added roots are reported as `stale` with `configured; scan required`; the request returns before any recursive scan. The service stages and syncs a sibling file, then atomically replaces the config before publishing the edit. A failed save leaves the prior in-memory settings in effect.

`folders rebuild <id> --force` explicitly runs the recursive folder scanner for one configured root, replaces that root's indexed rows in the service search generation, and returns the new generation plus indexed entry count. Rebuilt roots remain `stale` until watcher baseline guarantees exist.

The autonomous host starts directory watchers in the background. It loads the saved index of each root first and then checks it with the change journal. A root without a usable saved index or journal gets a full scan, see [ADR 0011](adr/0011-saved-index-with-journal-position.md). A catch-up check follows once the first Windows read is armed. Unavailable roots retry on their own workers. Retiring a root signals its old worker to release its handles without waiting on the request loop. A blocked OS open can outlive host shutdown in a process that stays running.

Watcher events wake the service, which waits 200 ms to group a burst. File and folder changes are rechecked on disk and published as a small update over the root's last full scan. A created or moved folder is read with its contents. Above 32,768 changed rows, the update is merged into the main index in memory. Doubtful changes request a full scan. See [Known limitations](26_known_limitations.md) for the list. Each two-second tick admits up to four roots for a full scan in oldest-due order. Periodic checks are five minutes apart. On drives with a change journal, such a check reads the Windows change journal and lists only the folders that changed. A full scan replaces this check once a day, or when the journal cannot tell. Drives without a journal get a routine full scan about every 30 minutes. See [ADR 0009](adr/0009-change-journal-without-administrator-rights.md). Above 16,384 buffered notifications for one root, an overflow marker requests a rescan. A single worker scans and builds a replacement generation. Changes during that scan can queue one follow-up per root. Searches continue against the published generation. Removing a root invalidates older builds and cancels outstanding searches.

## Coverage and recovery

A full scan reads folders ahead on up to four threads, and at most half of the processor threads. Results do not depend on their timing. The scanner admits up to 20,000,000 entries per root and 64 directory levels. An aggregate estimated 768 MiB budget for retained search data can reduce coverage earlier. It accounts for distinct names, folders and entry data across roots, see [ADR 0010](adr/0010-compact-in-memory-index.md). This estimate does not cap total process memory. A live replacement, cache decode buffer or search still using a prior generation can increase peak memory.

An offline report publishes an empty set for the affected root. An I/O error keeps prior results and reports failure. A partial scan reports its coverage limit and does not replace the last complete scan timestamp. Cached results stay stale until checked. See the user guide for privacy and cache controls.

Check `ffinder folders` or `ffinder diagnostics collect --output json` for scan activity and the UTC time, count and duration of the last complete scan. A failed, offline or partial traversal leaves the prior successful observation intact. The optional `.health` checkpoint is matched to the saved config by modification time, length and root position. Treat it as diagnostic evidence only. If unavailable, the service continues indexing and reports that history is unavailable.

Search JSON and CSV output includes source identity. Path-only output remains one path per line.

## Deferred

- Network-share manual behavior checks.
- Installer/service lifecycle.
- Content indexing.
- ACL-aware enterprise filtering.
