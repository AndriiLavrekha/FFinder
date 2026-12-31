# Window Reference

How the search window behaves in detail, for contributors and testers. For daily use, read the [user guide](21_user_guide.md).

The window is part of `ffinder.exe` and talks to the background service over the same named-pipe protocol as the command line. It never reads the index files. The [file tools](21_user_guide.md#file-tools) are different: they work on files directly, under the user's account.

## Run

```powershell
ffinder        # opens search with the tray icon
ffinder tray   # quiet tray startup
ffinder gui    # plain window without a tray (compatibility/diagnostics)
```

The GUI uses the current Windows account’s private named pipe. If the background process is missing, start `ffinder tray` under the same account.

See the [unified shell](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/35_unified_app_shell.md) for the icon's menu, hiding, the single instance and who may stop the service.

## Search

An empty or whitespace-only field opens the file list. The service sorts indexed files across locations, by full path unless another column is chosen, then returns 100 at a time. Both layouts fetch more as rows scroll into view. The window keeps up to three pages, discards old generations and shows a provisional first-scan preview before the first full list is available. Folder entries are available via a typed query.

Search runs automatically 120 ms after the last edit in both the tray window and the standalone GUI. Each edit cancels the previous search, clears its selection and starts a new first page. While the worker finishes a superseded request, the GUI keeps only the newest pending query. Clearing the field cancels the timer and the request. While a new search runs, the previous rows stay visible but cannot be selected or opened. Enter skips the delay and selects the first result. Stop cancels either pending or running work. Saved filters run on selection.

A visible, completed search checks for a new index generation every three seconds. When the index changes, the GUI refreshes the first page in the background. The selected path stays highlighted if it is still on that page. Pending edits and cancelled searches take priority. The service connection retry schedule remains separate. Queries interrupted by service unavailability can resume after reconnecting.

Try a filename and extension filter together.

```text
src ext:rs
```

The result table shows:

- name with an icon for its type; words of the query are highlighted in names and folders;
- folder that contains it (the full path if the name column is hidden);
- indexed size in decimal units (1 KB is 1000 bytes), modification and creation time in the local time zone, with the total of all indexed files inside for a folder, and `unknown` for legacy rows missing metadata;
- type with its extension, such as `Document (PDF)`, `Picture (JPG)`, `File (BIN)` or `Folder`. It is hidden until chosen. Sorting by it keeps equal types together.

Double-click a row to open it. Right-click it to open it, show it in its folder, or copy its path or name. Right-click a column heading to choose columns. The dragged width of a column is saved, except for the folder column, which fills the window.

A narrow window shows two lines per file instead of the table. The type buttons under the search box add or replace a `type:` term in the visible query, so the query always says what is searched.

Select a column heading to sort by it, and again to reverse the order. Size and modification date start with the largest and newest. The service sorts every match, not only the loaded rows. Searches start with the best match (`crates/query-engine/src/rank.rs`). The file list and searches each save their own choice, and the **Sort** menu next to the type buttons returns to **Best match**. A first-scan preview stays in path order until the index is complete. The virtualized table supports horizontal scrolling. Select a row to enable **Open**, **Show in folder** and **Copy path** in the status bar. Near the end of the list, the GUI asks for a longer first page, up to 1,000 matches, which avoids mixing two index generations.

## Status And Freshness

The Settings and Index status pages show indexed volumes, folder roots, service health, current generation, client SID, dirty/replaying volumes, stale/offline folder roots, rebuild-required state, and service-unavailable state.

`rebuild_required`, `dirty`, and `replaying` freshness are visible warnings. The GUI does not bypass service authorization. A folder root is shown as **Up to date** (`fresh`), **Checking for changes** (`stale`), **Partly indexed** (`stale` with partial coverage) or **Offline**. See [Folder indexing](20_folder_indexing_fallback.md#freshness).

## Connection State And Root Advisories

Service condition is reported in two independent layers, because a single degraded folder root does not mean the service is degraded.

The **connection state** covers the client's relationship with the service. Each non-nominal state shows a banner and one safe next action:

| State | Meaning | Actions enabled |
| --- | --- | --- |
| `Connecting` | No status reply yet this session | No |
| `Starting` | Service answers; index still coming up | Yes |
| `Connected` | Nominal; no banner shown | Yes |
| `Rebuilding` | Service reports a rebuild is required | Yes |
| `ShuttingDown` | A shutdown was accepted | No |
| `Disconnected` | Transport failure; auto-retry is running | No |
| `PermissionDenied` | Service refused this client | No |

`Starting` and `Rebuilding` keep actions enabled because the service does answer requests; results may be incomplete and the banner says so. `Disconnected` and `PermissionDenied` both auto-retry on a doubling backoff capped at 30 seconds — permission can be regained, so denial is retried, but never at the initial one-second rate.

The status bar shows the number of locations and any offline count. Click it for Index status. Each location shows its path, freshness and available scan details. An offline folder does not disconnect the service. Settings lists the locations with **Rescan** and **Remove**. **Add drives or folders** opens setup, which also accepts folders dropped on the window.

## Shortcut from Any Program

Ctrl+Alt+F opens the window, or hides it if it is in use. The tray registers the keys with Windows, see [ADR 0005](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/adr/0005-tray-session-and-shutdown-boundary.md). Settings records new keys, turns the shortcut off and reports keys that another program holds. The standalone GUI has no shortcut. Opening the window selects the old query, so that typing replaces it.

## Keyboard-First Result Actions

Results can be driven entirely from the keyboard:

| Key | Action |
| --- | --- |
| `Down` / `Up` | Move the highlight; clamps at the ends rather than wrapping |
| `Enter` | Open the highlighted result |
| `Ctrl+Enter` | Open the containing folder |
| `Space` | Preview the highlighted result |
| `F2` | Rename the selected files |
| `Ctrl+K` | Open Tools |
| `Shift+Up` / `Shift+Down` | Select a range |
| `Ctrl+C` | Copy the selected files and their paths |
| `Ctrl+Shift+C` | Copy the selected paths as text |
| `Delete` | Ask, then move the selected files to the Recycle Bin |
| `Esc` | Return to the search box; in the search box, clear it; in Settings, return to search |

The first Down selects the first result. Enter in the search field selects the first result, which a second Enter opens. If the results are not there yet, Enter runs the query immediately and selects the first one when they arrive. File shortcuts are suppressed while typing or waiting for a search. Editing the query or removing a folder clears results and disarms the previous selection.

Sorting moves rows, so the highlight follows the selected *file* if it is in the first page of the new order. Loading more rows keeps the current highlight; running a new search clears it.

Actions use the installed Windows Explorer executable and the egui clipboard. Launch requests require an absolute filesystem path. A launch failure produces feedback above the results. Paths are copied and opened with backslashes.

Reopening the HUD after hiding it restores focus to the search box and retains the previous results and highlight, so a hidden HUD resumes where it left off. Closing the window continues to hide rather than exit.

## Faster start

Settings displays the active cache directory and preference reported by the host. **Clear saved files** discards saved indexes, **Disable and clear** also persists an opt-out, and **Turn on** queues fresh indexing. Changes during an active scan can be refused. Wait for the scan to finish and retry. Use Index status for the state of each location.

## Local Profile

The Settings view includes a local profile surface. On startup, it resolves `%LOCALAPPDATA%\FFinder\profile.ffprofile` when no profile path has been selected and loads it when present; users can still enter another profile file path under **Advanced**, load saved filters/bookmarks, save the current search text as a named filter, and save a named bookmark path. It also retains the selected panel, accepted metadata warning, window placement/size, sort choice, and result-column visibility/width.

Profile files use the project-owned versioned `FFINDER-USER-PROFILE` text format. These controls operate on local files only. They do not contact IPC, do not query the service directly, and do not bypass service authorization. Saves occur after user preference changes through an atomic local-file replacement; search results, IPC responses, service status, and credentials are not profile data.

## Metadata Warning

The GUI explains that processes under the same account can see indexed metadata. Search does not recheck file permissions for each result.

## Current limits

- Searches are not recorded. The window keeps the last 200 opened files unless this is turned off.
- Results are not filtered by file permissions.
- See the [known limitations](26_known_limitations.md) for the rest.
