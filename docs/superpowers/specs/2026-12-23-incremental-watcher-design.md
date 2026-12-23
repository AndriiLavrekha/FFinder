# Incremental Watcher Updates Design

- Date: 2026-12-23
- Status: Approved in conversation. Section 9 replaces the parts about folder changes.
- Scope: make single-file edits searchable without rescanning the whole root.
- Related: ADR 0003, ADR 0006, `docs/20_folder_indexing_fallback.md`, `docs/39_index_scalability_and_persistence.md`.

## 1. Problem

One edited file costs a full walk of its root, a full index rebuild and a full cache write. On 100,000 files a rename became searchable after 1.8 to 3.0 s. The service drains watchers only on a 2 s tick, and the scan itself took about 1.5 s, so a faster scan alone would not fix the delay.

**Target:** in `folder_baseline`, a rename becomes visible in under 500 ms on 100,000 files. This applies after startup and is reported as `settled_rename_visible_ms`. The older `rename_visible_ms` falls inside the watcher's one-time catch-up scan, so it still measures a full scan.

## 2. Decisions

1. **Overlay, not mutation.** A root keeps its immutable main partition. Edits live in a small second partition, plus a sorted list of hidden main rows. Searches keep using immutable snapshots without locks. Rejected: editing posting lists in place, because searches would block; rescanning one subfolder, because the whole root index would still be rebuilt.
2. **Events name paths to recheck, not facts.** The worker reads each path from disk. Missing means remove. Present means add or update. Rename events therefore need no pairing, and the notification parser does not change.
3. **When unsure, scan.** Every doubtful case queues the existing full scan.
4. **The disk cache is written only by full scans.** Startup already rescans after restoring the cache.

## 3. Data flow

1. A watcher worker queues events and signals a wake event.
2. The serve loop waits 200 ms from the first signal, then runs the host tick. Later signals do not extend the wait.
3. The tick passes targeted paths to `ServiceCore::queue_folder_paths`. Other outcomes queue a full scan as they do today.
4. When no scan is running or queued, a worker rechecks the paths and builds the patched engine.
5. The service thread publishes it under the existing generation check. If nothing changed, the generation stays the same.
6. The next full scan replaces the main partition and the overlay together.

The scheduled safety scan stays at five minutes. [ADR 0009](../../adr/0009-change-journal-without-administrator-rights.md) later replaced most of these scans. The host derives its tick number from elapsed time, because wake-ups would otherwise make it run early.

## 4. Recheck rules

The recheck shares the scanner's code for exclusions, path format and metadata. It skips paths at or below an excluded name, paths inside the cache directory, and the root itself. Links and other special files count as missing, because the scanner does not index them.

## 5. Full scan fallbacks

- A folder is created, renamed, deleted, or swaps with a file. A date change on a known folder is a normal update.
- The watcher overflows, goes offline, comes online, or reports a path outside the root.
- More than 1,024 queued events or paths. The previous event limit was 64.
- Hidden rows plus overlay rows exceed 4,096, or the root would exceed its entry limit.
- A path component contains `~` followed by a digit, because Windows may report short names.
- The reported spelling differs from the indexed one only by case. This includes case-only renames and case-sensitive folders.
- The root uses include rules. A new folder that no rule matches is not indexed, so the index cannot show whether it is new.
- The root has no published rows, or only rows restored from the cache.
- Metadata cannot be read, the root is unavailable, the memory budget is exceeded, or another update was published first.

## 6. Limits

- Edits wait while any full scan is running or queued.
- New and changed rows come after a root's unchanged rows in typed search until the next full scan. The file list stays in path order.
- Large folder operations, such as `npm install` or a branch switch, keep today's speed.
- A deleted name can stay in the disk cache until the next completed full scan. That is normally five minutes, or longer if the service stops first.
- Each batch reads through the root's rows once on the worker. [ADR 0010](../../adr/0010-compact-in-memory-index.md) made this pass cheap and raised the row limit.

## 7. Boundaries

The IPC protocol does not change. There are no new unsafe blocks or Windows APIs. The wake signal reuses the event wrapper inside `ffinder-ipc`. An update does not mark a root `Fresh`, because that needs separate work.

## 8. Testing

- A seeded random test applies file edits and compares the patched index with a fresh scan, in both search and file list.
- Each index and recheck fallback has a direct test.
- A live host test uses a 60 s tick, so only the wake signal can make an edit visible in time. It also checks that no full scan ran.
- `folder_baseline` provides the before and after timing.

## 9. Folder changes

Added later on 2026-12-23. Folder changes no longer need a full scan.

- A path from a created, removed or renamed event is marked. If it is a folder, the worker lists everything inside it with the scanner's own code. Indexed rows inside it that the list does not contain are removed. This also covers a folder that took the place of another one.
- A folder that is missing or became a file loses all its rows. A modified event on a known folder only updates its date. An unknown folder without the mark is skipped, because the last full scan reached a limit before it.
- Above 1,024 waiting paths, the deepest paths are replaced by the folders that contain them, marked, until half of the limit is left. A full scan follows only if this reaches the root itself. The watcher now holds 16,384 events.
- Above 32,768 hidden and changed rows, the overlay is merged into a new main partition in memory. The disk is not read.
- A path that Windows denies access to is skipped. A full scan cannot read it either, and system files that change all the time caused one full scan after another on a real system drive.
- A possible short name inside a folder makes the worker list that folder. Only a short name directly in the root needs a full scan.
- A full scan requested by a refused update waits until nine times the length of the last scan has passed. Scheduled and other requested scans do not wait.
- Updates may exceed the 768 MiB index budget by one sixteenth, so a root that fills the budget still receives changes.
- The seeded random test now also creates, replaces, renames and deletes folders.
