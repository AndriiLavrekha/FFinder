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

Root management commands go through the service IPC boundary and do not edit the config store directly. ServiceCore supports both in-memory roots for tests/dev hosts and file-backed mutation through the project-owned `ffinder-folder-roots-v1` config text. Newly added roots are reported as `stale` with `configured; scan required`; add/remove does not start a recursive scan.

`folders rebuild <id> --force` explicitly runs the recursive folder scanner for one configured root, replaces that root's indexed rows in the service search generation, and returns the new generation plus indexed entry count. Rebuilt roots remain `stale` until watcher baseline guarantees exist.

The service IPC contract also includes watcher event intake and forced reconciliation for watcher hosts. A watch event marks a configured root stale or offline and does not change search rows by itself. The daemon crate now has bounded, testable watcher poll/dispatch and reconciliation scheduler boundaries that feed existing `ServiceCore` requests, plus a Windows `ReadDirectoryChangesW` adapter boundary. The service-host crate has a bounded injectable folder runtime tick hook covered by named-pipe tests and a fail-closed startup policy: default and injected-tick modes never auto-start a runtime, while autonomous mode rejects the synchronous Windows watcher and requires configured roots. Automatic startup is reserved for a dedicated future folder-runtime phase after a nonblocking watcher exists and live evidence is accepted. Reconciliation runs the scanner again for one root, replaces that root's rows, returns the new generation and indexed-entry count, and keeps the root stale until a future production watcher baseline can prove freshness.

Search JSON and CSV output includes source identity. Path-only output remains one path per line.

## Deferred

- Nonblocking watcher implementation and autonomous service-mode runtime startup after live validation.
- Network-share manual behavior checks.
- Installer/service lifecycle.
- Content indexing.
- ACL-aware enterprise filtering.
