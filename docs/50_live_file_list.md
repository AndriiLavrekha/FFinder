# Phase 21 live file list

December 22, 2026 · Windows x64 · private Preview 21

## Reference and scope

The public Everything [results guide](https://www.voidtools.com/support/everything/results/) describes matching files and folders when the field is empty. Its [index documentation](https://www.voidtools.com/support/everything/indexes/) describes fast name and path sorting. The [search guide](https://www.voidtools.com/support/everything/searching/) describes immediate filtering. These are behavioral references. Page size and the file-only default are FFinder choices based on the request.

With configured locations, an empty or whitespace-only search displays files in ascending case-insensitive full-path order until another column is chosen. Folder rows are available through a typed query such as `type:folder`. Configured exclusions, access restrictions and existing coverage limits apply. The first-run location picker still takes precedence on an empty profile.

## Implementation

- Each immutable index partition stores one additional 32-bit offset per file. The query engine merges the sorted lists and can skip ordered runs before the requested offset. Cached restores rebuild this ordering from validated rows. No snapshot format migration is required. Another order is sorted on first use and kept per partition, which takes a second 32-bit offset per file. Small updates reuse it.
- Before a first index is available, the scanner tracks a provisional count and the first 100 file paths seen so far. Only admitted files enter the preview. The UI checks progress about every 750 ms. A short scan can finish between checks. Preview rows are not committed to the cache. Scrolling beyond the first 100 becomes available when the first folder publishes.
- The complete list grows as further folder indexes publish. Background rebuilds retain the prior results until replacement. Idle windows check status about every three seconds. The GUI uses the existing cancellable search lane and an additive protocol 4 file-page response. Upgrade the app and service together.
- Both the table and stacked layout request 100 rows at a time. The GUI retains at most 300 browse rows, can reload earlier pages and avoids mixing generations. A generation change refreshes the visible area. Typed searches use the same sort choice. Without one, each folder root is listed in path order.

## Validation

- Formatting, strict Clippy and 546 active tests passed. Eleven opted-in tests were ignored in the default suite. Four optimized recovery tests and a new process-level browser test passed.
- A real service on a temporary profile with two roots in reverse alphabetical order returned 248 files on three pages, omitting directories and excluded files. The test verified insertion, deletion and cached restart.
- An additional cold scan with 20,000 temporary files returned provisional counts of 257, 14,363 and 20,000 before publication. These are service observations. UI refresh timing differs.
- Automated UI tests simulated wheel input in 650- and 1,200-point windows. They checked the initial page size, deferred second request, bounded retention, reverse scrolling, generation changes, progressive refresh and clearing the filter.
- A release-mode two-million-row synthetic index returned 100 rows at offsets 0, 1,000,000 and 1,999,900 in 54, 25 and 29 microseconds respectively in one run. These single samples exclude IPC and rendering. The estimated retained index size was 610,077,235 bytes. The cached restore and last-row query passed.
- Release packaging, all 22 MSI payload hash comparisons and Preview 20 to 21 read-only preflight passed. No live upgrade was performed. Windows was locked during the visual check, so interactive desktop confirmation remains pending.

## Try it

Use the tray menu to shut down the old server and exit the old tray before installing. Open FFinder with the search box empty. Scroll down past the first 100 files, type a filename and then clear the field. Check Diagnostics for partial coverage if expected files are absent.
