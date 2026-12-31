# Folder Indexing Reference

How FFinder reads and watches the places you choose, for contributors and testers. For daily use, read the [user guide](21_user_guide.md#choose-drives-and-exclusions).

FFinder indexes every chosen drive or folder as a *folder root*. It works under the user's own account and needs no administrator:

1. A full scan reads the names, sizes and dates below the root.
2. A Windows folder watcher reports changes, and FFinder rechecks only the changed paths.
3. A check about every five minutes finds what the watcher missed. On drives with a change journal it reads the journal. Other drives get a full scan about every 30 minutes.
4. The index is saved, so that the next start does not need a full scan.

The name "fallback" in older documents comes from the first design, in which an elevated service read NTFS drives directly. That path is not part of the releases.

## Drive setup

The setup in the window sends one FolderSetup request with up to 64 new locations and 128 shared exclusion rules. The service checks the batch and saves it in one atomic step before it schedules scans. The command line adds one folder at a time.

Windows exclusions use lowercase matching. An unreadable child directory or missing metadata produces partial coverage while readable siblings remain searchable. A partial traversal is saved for restarts too, marked as partial. A root has a maximum of 20,000,000 entries and depth 64. All roots share an estimated 768 MiB index budget. A drive can exhaust this budget before another finishes. A selected drive does not guarantee complete coverage.

## Rules

There are four kinds of rules:

- `prefix`: matches a relative path prefix under the configured root.
- `suffix`: matches a relative path suffix.
- `contains`: matches text anywhere in the relative path.
- `name`: matches the final file or directory name.

Rules reject empty values, NUL bytes, absolute paths, and parent-directory traversal. Exclude rules run before entries are indexed.

## Freshness

The service reports one of three states for a root:

- `fresh`: the last scan was complete, the watcher is known to report changes, and no scan or check for missed changes is waiting or running. Single changes that the watcher just reported can still take a moment.
- `stale`: anything else that is reachable. Examples are a saved index that is not checked yet, a running scan, paused indexing, a root without a working watcher, and a scan that could not read everything.
- `offline`: the path cannot be reached or is not a folder.

The service works this out for each request (`ServiceCore::is_current`). It is not stored.

## CLI

```powershell
ffinder folders [--output human|json|csv]
ffinder folders add <id> <path> [--output human|json|csv]
ffinder folders remove <id> [--output human|json|csv]
ffinder folders rebuild <id> --force [--output human|json|csv]
```

Root management commands go through the service IPC boundary and do not edit the config store directly. ServiceCore supports both in-memory roots for tests/dev hosts and file-backed mutation through the project-owned `ffinder-folder-roots-v1` config text. Newly added roots are reported as `stale` with `configured; scan required`; the request returns before any recursive scan. The service stages and syncs a sibling file, then atomically replaces the config before publishing the edit. A failed save leaves the prior in-memory settings in effect.

`folders rebuild <id> --force` explicitly runs the recursive folder scanner for one configured root, replaces that root's indexed rows in the service search generation, and returns the new generation plus indexed entry count. See [Freshness](#freshness) for the state that it reports.

The autonomous host starts directory watchers in the background. It loads the saved index of each root first and then checks it with the change journal. A root without a usable saved index or journal gets a full scan, see [ADR 0011](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/adr/0011-saved-index-with-journal-position.md). A catch-up check follows once the first Windows read is armed. Unavailable roots retry on their own workers. Retiring a root signals its old worker to release its handles without waiting on the request loop. A blocked OS open can outlive host shutdown in a process that stays running.

Watcher events wake the service, which waits 200 ms to group a burst. File and folder changes are rechecked on disk and published as a small update over the root's last full scan. A created or moved folder is read with its contents. Above 32,768 changed rows, the update is merged into the main index in memory. Doubtful changes request a full scan. See [Known limitations](26_known_limitations.md) for the list. Each two-second tick admits up to four roots for a full scan in oldest-due order. Periodic checks are five minutes apart. On drives with a change journal, such a check reads the Windows change journal and lists only the folders that changed. A full scan replaces this check once a day, or when the journal cannot tell. Drives without a journal get a routine full scan about every 30 minutes. See [ADR 0009](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/adr/0009-change-journal-without-administrator-rights.md). Above 16,384 buffered notifications for one root, an overflow marker requests a rescan. A single worker scans and builds a replacement generation. Changes during that scan can queue one follow-up per root. Searches continue against the published generation. Removing a root invalidates older builds and cancels outstanding searches.

## Coverage and recovery

A full scan reads folders ahead on up to four threads, and at most half of the processor threads. Results do not depend on their timing. The scanner admits up to 20,000,000 entries per root and 64 directory levels. An aggregate estimated 768 MiB budget for retained search data can reduce coverage earlier. It accounts for distinct names, folders and entry data across roots, see [ADR 0010](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/adr/0010-compact-in-memory-index.md). This estimate does not cap total process memory. A live replacement, cache decode buffer or search still using a prior generation can increase peak memory.

An offline report publishes an empty set for the affected root. An I/O error keeps prior results and reports failure. A partial scan reports its coverage limit and does not replace the last complete scan timestamp. Cached results stay stale until checked. See the user guide for privacy and cache controls.

Check `ffinder folders` or `ffinder diagnostics collect --output json` for scan activity and the UTC time, count and duration of the last complete scan. A failed, offline or partial traversal leaves the prior successful observation intact. The optional `.health` checkpoint is matched to the saved config by modification time, length and root position. Treat it as diagnostic evidence only. If unavailable, the service continues indexing and reports that history is unavailable.

Search JSON and CSV output includes source identity. Path-only output remains one path per line.

## Not covered

- Network shares and removable drives have not been tested by hand.
- File contents are never indexed.
- Results are not filtered by file permissions.
