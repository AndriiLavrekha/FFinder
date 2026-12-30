# FFinder User Guide

Status: pre-alpha packaging guide

FFinder is a local Windows file metadata search project. Current builds are preview artifacts for testing the CLI, GUI, IPC, and metadata-indexing boundaries. They are not production or enterprise releases.

## Before starting

Use a standard Windows account. Each account gets separate search settings in `%LOCALAPPDATA%\FFinder`. This version ignores older machine-wide settings in `%ProgramData%`. Review and add the folders you want in Settings. It leaves any older installation and its data untouched.

## Portable ZIP

The portable package (no installer) contains:

- `bin/ffinder.exe` — the single unified executable: CLI, tray + search window, and the background service role (see `docs/35_unified_app_shell.md`);
- the required MSVC runtime DLLs beside the executable;
- license, notice, security, release notes, and operational documentation.

### Launch and tray controls

1. Extract the entire ZIP to a local folder and open `bin\ffinder.exe`. The app opens search and starts or reconnects to your background process.
2. Review the locations and exclusions in setup, then choose **Start indexing**. Search results show file size, the modification and creation time in your time zone, and type. Folders show a dash for size.
3. Close the window to hide it. Click the blue folder with a magnifying glass in the taskbar notification area to reopen search. Windows may put it behind **Show hidden icons**. Opening the executable again restores the same window and results.
4. Right-click the icon for **Index status**, **Refresh connection**, service controls or **Exit FFinder**. Exiting FFinder also stops the background indexer.

For quiet startup, run `.\bin\ffinder.exe tray`. The explicit `gui` command opens a standalone window without a tray.

### Start FFinder with Windows

In **Settings → Startup at Windows sign-in**, choose what happens each time you sign in to this account, including after a restart.

- **Open the search window** starts FFinder and shows search.
- **Run in the background** starts indexing and puts the FFinder icon near the clock. Click it to open search.
- **Off** leaves FFinder closed until you start it yourself.

The change takes effect at your next sign-in. It leaves the current session running. If you use the portable ZIP, choose **Off** before moving or deleting it. You can turn startup back on from the new location.

## Choose drives and exclusions

The first time you open the search window with no saved locations, FFinder offers setup. Installing or starting the background service alone does not enroll drives. Use **Settings → Add drives or folders** to return to setup. Existing profiles keep their saved locations.

1. Review the checked local fixed drives. Removable drives start unchecked. Windows may classify an external SSD as fixed. Selections use drive letters, so a different disk mounted under the same letter can be scanned later.
2. To index only specific folders on a drive, uncheck the drive and drop the folders on the window, or paste full paths, one per line. For example, enter `C:\Users\Sam\Documents` and `D:\Photos` on separate lines. Avoid overlapping paths, including locations already added.
3. Review the exclusions. The initial list skips `$Recycle.Bin` and `System Volume Information`. Delete either line to include accessible entries. Each rule applies to every new location in this batch.

| Rule | What FFinder skips |
| --- | --- |
| `Private` | Files or folders named Private at any depth |
| `*.tmp` | Names ending in .tmp |
| `Users\Shared` | Relative paths starting with Users\Shared, including Users\SharedOld |

Rules ignore case on Windows. Use relative folders. To change existing rules, select **Exclusions** beside a location in Settings and choose **Save exclusions**. Its old results disappear until FFinder rebuilds that location. If another operation is finishing, wait for it and retry. The editor leaves custom rules it cannot display unchanged.

To reduce background work, choose **Pause for 15 min**, **Pause for 1 hour** or **Pause until resumed**. You can still search while paused. Results can be out of date until FFinder catches up. Select **Resume indexing** to continue early.

4. Choose **Start indexing**. You can search while the background process scans. Choose **Back to settings** to leave without adding locations.

Check **Index status** for offline or partial coverage. FFinder indexes names and metadata visible to your account. Access restrictions, scan limits and the shared memory budget can prevent full coverage. Review the [coverage limits](20_folder_indexing_fallback.md) before adding large drives. Earlier previews use case-sensitive exclusions. Avoid downgrading with sensitive exclusions in place.

## Search from Explorer

Turn on the option under **Settings → File Explorer**. Right-click a folder and select **Search with FFinder**. On Windows 11 it may be under **Show more options**. Type after the folder filter. FFinder searches indexed files only. Add the location through Settings if needed. If FFinder is already running, your other search stays open in its own window. Disable the option before deleting or moving a portable copy.

## Browse all indexed files

After choosing your locations, leave the search box empty. **All files** shows indexed files across all locations in ascending full-path order, ignoring case. The first request loads 100 files. Scroll down for more, scroll back up or drag the scrollbar to jump. The number below the list counts the available files, not just the page on screen. Folder rows are omitted. Use `type:folder` to find folders.

During the first scan, **Found so far** shows a running count and up to the first 100 paths discovered so far. The order can change as earlier paths are found. Once a folder finishes, the full published list becomes scrollable. Further folders join as their scans finish. Existing results remain available during rebuilds. Check **Index status** for offline or partial coverage.

Type to filter immediately. Clear the query to return to the beginning of the file list. Install the matching app and background process together. Close the older tray and stop its server before upgrading.

## Tabs, filters and saved searches

Choose **New tab** or press **Ctrl+T**. Each tab keeps its search and sort order while the window is running. Use **Ctrl+Tab** to switch and **Ctrl+W** to close a tab.

Choose **Filters** and combine extensions, file type, a folder, a size range in whole MB or dates. **Apply filters** adds the terms to your search. You can edit or remove those terms directly.

Choose **Saved** and give the current search a name. A smart folder runs the search again whenever you open it. For example, save `type:document modified:week` to find documents modified in the last seven days. Right-click a result to pin or unpin it. **Saved** lists pinned files and folders along with smart folders.

## Searching

The CLI search command is:

```powershell
.\bin\ffinder.exe search "src ext:rs" --limit 50 --output human
```

When no folders are configured, select **Choose drives and folders** to open setup. Once a folder is indexed, start typing a filename or path. Results update automatically as you type. Add a filter such as `ext:pdf` to narrow the results. The **?** button shows examples to try:

| Type | To find |
| --- | --- |
| `report 2026` | Both words, in the name or folder |
| `"annual report"` | Exactly this text |
| `report -draft` | Names and folders without a word |
| `ext:pdf,docx` | Some file types |
| `type:folder` | Folders. Also `file`, `document`, `picture`, `video`, `audio`, `archive`, `app` and `code` |
| `size:>100MB` | Larger files and folders. Units are B, KB, MB, GB and TB; 1 KB is 1000 bytes |
| `size:big` | At least 100 MB. Also `huge` for 1 GB, and `empty` |
| `modified:week` | Changed in the last 7 days. Also `today`, `yesterday`, `month` for 30 days and `year` for 365 |
| `modified:>=2026-01-01` | Files changed since a date |
| `path:projects` | Files inside folders with this name |
| `in:"C:/Projects"` | Directly inside this folder |
| `within:"C:/Projects"` | Anywhere inside this folder |

Everyday words work too. Type `report last week` or `big videos`, and FFinder offers the filter as a button below the search box. It does not apply it on its own, because the words can also be part of a name.

The buttons under the search box, such as **Pictures**, add the matching `type:` term. Save a search under **Settings → Saved searches**.

To see what fills a drive, select the pie chart button next to the search box. It lists your drives, then the largest folders and files as bars. Select a folder to look inside, or a name in the path above to go back. **Backspace** goes up one folder and **Escape** returns to the search. In the results, right-click a folder and select **Show what fills it**.

Select **Map** instead of **Bars** to see everything at once. Every file is a rectangle inside its folders, and a larger rectangle means more space. Colors show the file types. Point at a rectangle for its size and path, select a folder name to look inside, double-click a file to open it, or right-click for more actions. Very small files are left out. FFinder remembers which of the two you chose.

**Find duplicates** on the same page looks for files of at least 1 MB with exactly the same contents in the folder that you see, or in all locations. FFinder compares files of the same size byte by byte, so large folders can take a while. Folders of Windows and of programs, such as `AppData`, are left out unless you start inside one. Select the copies that you do not need, or **Select all but the oldest copy**, and move them to the Recycle Bin. One copy always stays. Leaving the page stops the search.

In a list of folders, the **Size** column shows the total size of all indexed files inside each one. Excluded and unreadable files do not count, and a file with several names counts once for each name.

The best match comes first: names that are exactly your words, then names that start with them, then names with your words at the start of a word, then the rest. Files whose folder matches but not their name come last. Similar names in `AppData`, `Windows`, `node_modules` and folders that start with a dot come after your own files. Of equally good matches, the newest is first. Select a column heading to sort by it instead, and **Sort → Best match** to go back. Searches and the file list each remember their order. The CLI keeps path order.

Files that you opened before come first when their name matches. FFinder remembers the last 200 in your settings file on this PC. Turn this off or clear the list under **Settings → Opened files**.

If nothing matches, FFinder looks for a word that is one typo away: `reprot` finds `report`. A line above the results tells you which words it used. Text in quotes is never corrected.

**Enter** goes to the best match, and a second **Enter** opens it. **Stop** cancels a pending or running search. Clearing the field restores the path-sorted file list. Double-click a result to open it. Right-click it to show it in its folder or copy its path or name. The same actions are at the bottom right. Scroll to load further matches. A change to the index can restart the list at the first page.

Leave a search open to follow file changes. Once indexing catches up, the results refresh automatically, including searches that initially found nothing. Refresh starts at the first page and keeps your selected file highlighted if it is still there. A search interrupted by a lost connection can resume when the service returns.

Regex matching is available for filename/path metadata through an explicit `regex:` query term:

```powershell
.\bin\ffinder.exe search "regex:^report-[0-9]+\.txt$ type:file" --timeout-ms 1000 --output json
```

Regex patterns are capped at 128 bytes, parsed before evaluation, and remain cancellable through timeout or Ctrl+C. Regex mode does not search file contents.

### Keyboard Shortcuts

Press **Ctrl+Alt+F** in any program to open FFinder, and again to hide it. Type right away to replace the last search. Change the keys or turn the shortcut off in **Settings → Keyboard shortcut**, which also says if another program already uses them. The shortcut works while the FFinder tray icon is running. On keyboards with AltGr, AltGr+F counts as Ctrl+Alt+F.

Press **Down** or **Up** in the search box to select a result. The counter shows your position. With the results selected, **Enter** opens the file, **Ctrl+Enter** opens its containing folder, **Ctrl+C** copies the file and **Ctrl+Shift+C** copies its path. Press **Escape** to return to the search box, and again to clear it. Editing the query clears the selection.

Hold **Ctrl** and click to choose several results, or **Shift** to choose a range. Then:

- Drag them into a folder, an email or a chat. FFinder copies the files and never moves them.
- Press **Ctrl+C** and paste them somewhere else. In a text field you get their paths.
- Press **Delete** to move them to the Recycle Bin. FFinder asks first and never deletes files for good. Files that Windows cannot put in the Recycle Bin, for example on a network share, stay where they are.

Press **Space** on a selected result to look into the file without opening it. You see the start of a text file, or a picture if Windows has one for this type, as for photos, videos and many PDF files. **Up** and **Down** go on to other results, and **Space** closes the preview. Files that are only online are not downloaded.

When your chosen columns do not fit, FFinder shows two lines per result and a **Sort** menu. Widen the window, drag columns narrower or hide some to restore the table. Right-click a column heading to choose columns. The **Type** column shows what a file is, such as `Document (PDF)`, and sorting by it keeps equal types together.

Hiding the search window keeps your results and highlight; reopening it from
the tray puts the caret back in the search box.

## Faster start

FFinder saves filenames, paths, file sizes, modification and creation times, file types and search lookup data for faster restarts. It never saves file contents in the index. Only a preview or a [file tool](#file-tools) that you start, or an AI client that you allowed with `--allow-content`, reads them. The standard local Windows profile has caching on by default. Custom configuration paths and redirected profiles require explicit opt-in. The exact location appears in **Settings → Faster start**.

- **Clear saved files** removes saved indexes. If caching remains on, FFinder saves them again later, within about 30 minutes or after the next full scan.
- **Disable and clear** removes those files and remembers the opt-out. Search continues in memory.
- **Turn on** turns saving back on and queues fresh scans.

The controls leave your files, configured folders, saved filters and preferences intact. If a scan is running, wait for it to finish and try again. If you want to opt out before opening the new build for the first time, stop earlier versions, then run `.\bin\ffinder.exe admin cache disable` from the extracted directory.

After a start, FFinder shows the saved results and then checks what changed since. Until that check or a full scan finishes, results can include old names. Open Index status to see each folder’s status. If the cache is missing or damaged, FFinder scans the folder again.

## Folder Roots

Folder fallback state can be inspected with:

```powershell
.\bin\ffinder.exe folders --output human
```

In **Settings**, choose **Add drives or folders** and enter an absolute path such as `C:\Projects`. Use **Rescan** to scan a folder again or **Remove** to stop indexing it. Removing a folder from FFinder leaves your files on disk intact. An invalid path retained from an older configuration can be removed and re-added with an absolute path.

### Rescan every location

Choose **Settings → Rescan all** to force a fresh scan of all saved drives and folders. FFinder checks the current location list and scans each location in turn, using your saved exclusions. Keep FFinder running until the summary appears. You can search or hide the window in the tray while it works.

Each successful scan replaces that location’s results, drops deleted paths, updates metadata and refreshes the saved index when caching is enabled. An empty location loses its old snapshot. Rescanning leaves your files and settings intact. **Clear saved files** only removes the saved indexes.

Review warnings for inaccessible folders, offline drives and cache failures. A failed scan can leave previous results in place. Correct the problem and use **Rescan** beside that folder to retry.

Select the number of locations in the status bar to see scan progress, offline folders, and the UTC time, count and duration of the last complete scan. **Refresh** requests current information. Search uses the previous index until the replacement is ready.

A folder can contribute up to 20,000,000 entries and 64 directory levels. Many different names and the combined size of all folders can reach the memory budget earlier. If coverage is partial, reduce the number or size of the folders. If a scan fails, check folder permissions and retry. A missing folder can have no results until it comes back online. Date filters use the UTC modification date. Press **Stop** to cancel a running search.

If a folder is offline, reconnect it and refresh. Other folders remain searchable. A completed scan can still be marked stale when recent changes have yet to be verified.

## Diagnostics

Use the CLI diagnostics command for a combined read-only service-health snapshot:

```powershell
.\bin\ffinder.exe diagnostics collect --output json
```

This reports service health, volume freshness, dirty reasons, folder-root state, generation, and client SID. The output and support bundle can identify your Windows account and include full folder paths. Review and redact personal information before sharing either one.

To print a read-only repair plan:

```powershell
.\bin\ffinder.exe diagnostics repair-plan --output json
```

The plan recommends operator actions from service status, such as rebuilding a volume or rescanning a stale folder root. It does not execute the action.

To write a minimal support bundle:

```powershell
.\bin\ffinder.exe diagnostics bundle .\ffinder-support-bundle --output json
```

The bundle contains `FFINDER-DIAGNOSTICS.txt` and `service-state.json`. Add explicit logs only when you choose the file:

```powershell
.\bin\ffinder.exe diagnostics bundle .\ffinder-support-bundle --include-log .\ffinder-service.log --output json
```

Each included log must be a regular file no larger than 1 MiB. The command does not repair indexes, include search results, discover logs automatically, read local profile files, or enable telemetry.

## Update checks

FFinder asks once whether it may check GitHub for new versions. Nothing is requested before you agree. When a newer version is available, choose **View release** to open its page, **Skip this version** to hide it, or **Later** to be reminded after the next daily check. Checks run while the window is open.

Change this under **Settings → Updates**. **Check now** asks GitHub once and also shows a version you skipped. Prereleases are not announced.

When FFinder is in the tray, a Windows notification announces each new version once. Select it to open the window with the update options. It waits while a full-screen program runs or the screen is locked. Windows can hide it during Do not disturb.

A copy installed with the MSI can also install updates. Choose **Install and restart** in the notice, or turn on **Install updates automatically** in Settings. Automatic updates install after you close the window, and FFinder restarts in the tray. FFinder installs only files signed with the project's update key. If an update fails, the previous version stays and FFinder shows the reason. The installer log is in `%LOCALAPPDATA%\FFinder\updates\install.log`.

## Local Profile Data

Phase 10 adds a project-owned data boundary for optional local history, saved filters, bookmarks, and file-list export/import. The CLI can read and write explicit local profile files:

```powershell
.\bin\ffinder.exe profile default-path --output json
.\bin\ffinder.exe profile record-search .\profile.ffprofile "src ext:rs" --history-limit 20 --output json
.\bin\ffinder.exe profile add-filter .\profile.ffprofile "Rust sources" "ext:rs path:src" --output json
.\bin\ffinder.exe profile add-bookmark .\profile.ffprofile "Workspace" "D:\depot\FFinder" --output json
.\bin\ffinder.exe profile show .\profile.ffprofile --output json
```

The default profile path policy is `%LOCALAPPDATA%\FFinder\profile.ffprofile`. Reporting that path does not create the file or enable automatic history capture.

File-list export/import uses a separate project-owned text format:

```powershell
.\bin\ffinder.exe file-list export .\files.fflist --source manual "D:\depot\FFinder\Cargo.toml" --output json
.\bin\ffinder.exe file-list import .\files.fflist --output json
```

These commands operate on explicit local files only. The GUI Settings view also uses the same profile format. At startup, the tray/HUD and plain GUI resolve `%LOCALAPPDATA%\FFinder\profile.ffprofile` when no profile path has been chosen; if that file exists it is loaded. The visible Settings path remains editable for a different local profile.

The GUI saves presentation preferences, saved searches and pins in your profile. You can turn off ranking by previously opened files and clear the list in **Settings → Opened files**. File activity and folder sizes have separate opt-ins. Changing the profile path does not change those settings.

Profiles written by current builds use `FFINDER-USER-PROFILE\t2`. Existing version 1 profiles load with deterministic GUI defaults (Search panel, default visible columns and widths, no saved sort or geometry, and history disabled unless the v1 profile enabled it); they are upgraded when next saved. Invalid or unsupported profiles are left unchanged and reported in Settings rather than replacing the active GUI preferences.

To reset GUI preferences, exit the tray or plain GUI, delete `%LOCALAPPDATA%\FFinder\profile.ffprofile`, then start FFinder again. To recover a custom profile, select its path in Settings and use **Load** after correcting or restoring it. Resetting this local file does not stop the service, alter indexed roots, or delete the index.

## Alpha Issue Triage

Phase 10 includes a local alpha feedback triage helper:

```powershell
.\bin\ffinder.exe alpha-triage summarize --issue A-1 correctness critical "query returns stale deleted rows" --issue A-2 ux medium "diagnostics label is unclear" --output json
```

Use this to summarize issue counts by `correctness`, `performance`, `ux`, `packaging`, and `feature`. The command reports whether high-priority correctness, performance, or packaging issues block a V1 candidate. It does not fetch remote issues or write local issue state.

## V1 Regression Check

Phase 10 includes a local deterministic regression check:

```powershell
.\bin\ffinder.exe v1-regression check --output json
```

This checks query/regex operation-count budgets and project-owned profile/file-list format roundtrips. It does not contact the service, run live filesystem tests, execute repairs, or replace full release verification.

## File Tools

Press **Ctrl+K** (or open **Tools**) to act on selected results without widening the scope. When no result is selected, compatible tools open a **Choose scope** picker offering your shelf (respecting the focused shelf item, if any) or a validated local folder path for **Copy to…**.

- **File shelf**: collect files across tabs, reorder or remove references, drag or copy files, and explicitly save local collections in `%LOCALAPPDATA%\FFinder\Tools`. Clearing the shelf never deletes originals.
- **What's using this file?**: lists current-session apps reported by Windows Restart Manager for one local file. Use **Cancel** to abort waiting; **Refresh** stays disabled until the previous Windows call finishes. Zero results do not prove a file is unlocked.
- **Rename… / Move to… / Copy to…**: review every output before applying. **Copy to…** applies editable index exclusions for covering indexed roots, skips excluded subtrees before descending, shows excluded counts, and asks for explicit acknowledgement if exclusions could not be loaded. **Use current query** runs through the IPC 9 candidate collector and requires fresh, ready volumes, verified service continuity, and `<= 1,000` items before authorizing writes. **Undo last rename…** and interrupted-change recovery use protected per-user records.
- **Tags…**: assign color-optional local tags in `%LOCALAPPDATA%\FFinder\Tools\tags` without modifying filenames or NTFS streams. Bindings verify file volume, file ID, and creation time. Use `tag:name` or `tag:"two words"` in Search (never sent to the indexing service). Rename updates ID-bound **Tagged searches** automatically; deleted tags block evaluation until repaired. Use **Missing items** to relink or forget unresolved bindings.
- **Search file contents…**: literal, explicit-**Start** text search over selected files or scoped `content:"..."` queries (pressing **Enter** opens scope review; debounced typing never opens the modal or reads files). Plain text files (UTF-8 and BOM-marked UTF-16 LE/BE) stream incrementally up to 32 MiB/file (1 GiB/job, max 2 concurrent readers, 10,000 candidates, 1,000 hits, 4 KiB snippets). Supported documents (`pdf`, `docx`, `pptx`, `xlsx`, `odt`, `ods`, `odp`, up to 8 MiB) run in a Low-IL restricted `extract-worker` child (5 s deadline, 128 MiB Job Object memory limit). Queries, document text, and snippets are cleared on close and never saved to the profile or index.
- **Compare…**: compare an ordered pair of files or folders directly on disk with **Swap**, status filters, bounded text diff (2 MiB/side, 20,000 lines/side, 2M steps), chunked byte verification (4 GiB/job cap), directional no-overwrite copy (new sibling name required for **Different** rows), and UTF-8 JSON report export (relative paths and labels only; refuses to overwrite an existing file).
- **Cleanup suggestions…** (under **Disk space**): six separate cards (empty folders, broken shortcuts, large temporary files >= 100 MB, installers >= 90 days, older downloads >= 90 days in an explicit Downloads root, and `target`/`bin`/`obj` build directories inside explicit project roots). Empty folders and build directories are strictly **Reveal-only**. Broken shortcuts are inspected passively inside the Low-IL worker (fixed local drives only, zero COM/network/icon resolution); only the `.lnk` file itself is eligible. Selected regular files move to the Recycle Bin one at a time after Cancel-focused confirmation and live revalidation against identity, active rule, and covering index exclusions.
- **Similar photos…** (under **Disk space**): orientation-corrected `9×8` dHash review inside the Low-IL worker (`<= 2,000` candidates, `<= 1,999,000` comparisons, session-only fingerprints, at most 32 cached `256×256` RGBA thumbnails = `8 MiB` cleared on close). Uses non-chaining frozen representative grouping with an in-memory `0..=12` slider, zero preselection, and a mandatory unselected keeper before single-file Recycle Bin moves. Scores are estimates, never certainty.
- **Inspect archive…**: streaming single-disk ZIP and read-only JAR inspector, literal **Find member names** search (control and BiDi overrides escaped visibly; row identity is `(FileStamp, ordinal)` so repeated names stay distinct), **Test integrity** (counts only, unsigned checksums do not prove authenticity), reviewed no-overwrite **Create ZIP…** (`120 s` deadline, manifest + CRC32 verification before publish), and reviewed **Extract listed members** (host-validated relative paths, `:Zone.Identifier:$DATA` origin propagation, identity-verified private staging, atomic no-replace publish, ownership-checked handle cleanup). Keeps the 8 MiB passive preview independent.
- **Convert…**: built-in isolated still-image conversions (**PNG → JPEG** with quality and white matte, **PNG → WebP**, **JPEG → PNG**, **JPEG → WebP**) and **Images → One PDF** (1 to 64 ordered images, `24 MiB` batch cap) running inside the Low-IL worker with independent output re-decode/verification, `:Zone.Identifier:$DATA` origin propagation (preserving the highest `ZoneId` across PDF inputs), and atomic no-replace publication. Optional external converters and handoff apps (FFmpeg, ImageMagick/HEIC, WinMerge, 7-Zip) stay disabled and hidden until installed, allowlisted, pinned by SHA-256, and verified against confinement requirements.
- **Quick launcher** (optional): under **Settings → Shortcut**, change **Shortcut opens:** from **Full search (default)** to **Compact launcher** (stored separately in `%LOCALAPPDATA%\FFinder\Tools\launcher`, leaving the 0.7.0 `profile.ffprofile` schema untouched). Press your global shortcut to toggle the compact modal with local file/folder hits (max 8 per group, ordinary queries only), recent files when enabled in your profile (rechecked on show and activation), verified zero-argument Start menu apps from trusted Windows install roots, a closed list of built-in **Windows Settings** pages, and FFinder tool commands. Leading `=` expressions (up to 256 bytes, 16 nesting levels, `+ - * /`, unary `-`, parentheses, and case-sensitive single `value unit in unit` conversions across `B, kB, MB, GB, KiB, MiB, GiB, mm, cm, m, km, g, kg`) evaluate strictly locally and never enter IPC, app lookup, recents, or history. Executables, scripts, shortcuts, unknown file types, and disguised `MZ`-header files default to **Reveal** instead of opening directly.

## MCP Server & Local Read-Only API

FFinder includes a strictly **read-only** `stdio` MCP server (`ffinder mcp`) backed by a shared `#![forbid(unsafe_code)]` Rust facade (`ffinder-api` / `ffinder-mcp`). It never mutates files, never opens a TCP port, never auto-spawns the background service, and never sends opened-file ranking history (`preferred: []`). Existing `ffinder ... --output json` CLI commands stay unchanged.

```text
ffinder mcp [--root <dir>]... [--allow-content] [--allow-archives] [--allow-tags] [--pipe <segment>]
```

- **Default tools** (always enabled): `index_status`, `list_roots`, `search_files`.
- **Opt-in tools** (omitted from `tools/list` and rejected on direct call unless enabled):
  - `--allow-content` enables `search_content` (literal search, 1–256 B needle, default max 200 files / 100 hits / 64 MiB total, `4 MiB` plain text / `8 MiB` docs via Low-IL `extract-worker`, 240-char BiDi-escaped snippets).
  - `--allow-archives` enables `inspect_archive` (read-only single-disk `.zip`/`.jar` listing via Low-IL streaming worker; never extracts).
  - `--allow-tags` enables `list_tags` and `search_by_tag` (read-only `FFTAG\0\x01` bindings; also unlocks `tag:` in `search_files`).
- **Path scoping (`--root`)**: repeatable flag restricting all search, content, archive, and tag outputs to local non-reparse NTFS directories outside `%LOCALAPPDATA%\FFinder` and `%LOCALAPPDATA%\Programs\FFinder` (ancestors of those folders such as `C:\`, `C:\Users`, `C:\Users\<name>`, `AppData`, and `AppData\Local` are also rejected as `--root` and hidden from index results). Invalid roots exit with code `2` and empty `stdout`.

Example client configuration (Claude Desktop, Cursor, VS Code, or Antigravity):

```json
{
  "mcpServers": {
    "ffinder": {
      "command": "C:\\Path\\To\\ffinder.exe",
      "args": [
        "mcp",
        "--root",
        "C:\\Users\\You\\Projects",
        "--allow-content"
      ]
    }
  }
}
```

Start FFinder first so the background service is running for `index_status`, `list_roots`, and `search_files`. Diagnostics and `--help` go to `stderr` so `stdout` carries strictly newline-delimited JSON-RPC 2.0 messages.

## Checksums

Every package should ship with `SHA256SUMS.txt`. Verify the portable ZIP before use:

```powershell
Get-FileHash .\FFinder-<version>-windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

The hash from `Get-FileHash` should match the corresponding line in `SHA256SUMS.txt`.
