# Known Limitations

This page lists what FFinder 0.8.7 cannot do, or does only in part. FFinder is an early preview.

**The most important ones**

- **It is unsigned.** Neither the program, the MSI nor the portable ZIP has a Windows code-signing certificate. Windows may warn you. [Verify the download](21_user_guide.md#verify-a-download).
- **Results can be a few seconds old,** and older on a very busy drive or during a full scan.
- **Any program under your account can ask FFinder for names.** Results are not filtered by file permissions.
- **Saved data is not encrypted.** That includes the index, settings, tags and histories.
- **Network shares, removable drives and ReFS** have not been tested by hand.
- **File contents are not indexed.** A search inside files reads them again each time.
- **Some things were never checked by hand,** see [Not tested yet](#not-tested-yet).

The rest of this page has the details. Some of it is technical.

## Not tested yet

- A second Windows account on the same PC, sleep and resume, a full night of running, and a clean PC.
- Going back to an older version.
- Dragging from the shelf, pasting in Explorer, and the shortcut in compact mode on a high-DPI screen.
- The compact launcher with real Start menu apps and Settings pages.
- Recovery after a real power cut, and a document reader that Windows cannot stop.
- `ffinder mcp` in Claude Desktop, Cursor or VS Code. It was tried in Claude Code, but not with real tags.

## Indexing and freshness

- A whole drive usually stays **Partly indexed**, or `stale` on the command line, because Windows protects some system folders. **Use current query** in the file tools then refuses to work, also if only one of several places is affected.
- The service role watches configured folder roots with thread-hosted watchers. A file or folder that is created, changed, renamed or deleted is rechecked and published on its own, without scanning the rest of the root. A new or moved folder is read with everything inside it. On a large, busy drive, such a recheck waits nine times as long as the last one took, so rechecks use at most a tenth of the time and results can be a few seconds behind. When more than 8,192 paths wait, the deepest ones are grouped and their folders are read instead. About every five minutes, FFinder checks for missed changes. On drives with a change journal it reads the Windows change journal and lists only the folders that changed. A full scan replaces this check once a day, or when the journal cannot tell. Drives without a journal get a routine full scan about every 30 minutes. A start loads the saved index and reads the change journal the same way. It needs a full scan if saving is off, if the drive has no journal, if the journal no longer reaches back to the last saved position, or if the last full scan is more than a day old. Saved results are searchable meanwhile. FFinder saves that position about every 30 minutes, and a busy system drive can keep only a few hours of changes.
- Changes wait while any full scan is running or queued. Changed rows are listed after a root's other rows in typed search until its next full scan. With the disk cache enabled, a deleted name can stay in the cache file until the next full scan that finds changes.
- When a change cannot be applied safely, that one root gets a full scan. On a drive without a change journal, this covers watcher overflow, offline and online transitions and more than 16,384 waiting events. On a drive with a change journal, FFinder first asks the journal about such a change. On every drive it covers more than 8,192 waiting changes that have no common folder below the root, possible Windows short names such as `LONGFI~1.TXT` directly in the root, names that differ only by case, roots with include rules, and read errors other than denied access. When one changed path or a journal that no longer reaches back asks for such a scan, it can wait up to nine times as long as the last scan took, and at least five minutes after a failed scan. Other changes still go through. Changes to paths that Windows does not let FFinder read are skipped.
- ReFS drives have not been tested.
- A missing root can lose visible rows until recovery. Failed traversals retain previous rows. A 20,000,000-entry limit per root, a 64-level depth limit or the aggregate 768 MiB estimated index budget can yield partial results. The budget does not cap temporary memory or total working set.

## File tools

The [user guide](21_user_guide.md#limits) has a table of the size limits.

- Bulk rename and Move to work on single files on local NTFS volumes. Folders can be copied, not moved. Move to stays on one volume.
- Renaming 1,000 files took 27 s on the development PC, because every step is written to disk.
- A file that was replaced or deleted after an interruption cannot be recovered automatically. Export the record to see its names.
- Undo of the last rename is all or nothing: one edited file refuses it.
- A damaged saved-collections file cannot be reset from the window.
- **What's using this file?** shows only your own sign-in session, so services rarely appear. It can miss a program. After **Cancel**, **Refresh** waits until Windows has finished the last request.
- A copy stopped by a crash can leave a `.ffinder-*.tmp` file in the destination folder.
- Copy to skips entries matching editable index exclusions for covering indexed roots and shows an excluded count and sample during review. If exclusions cannot be loaded or custom rules are present, review requires explicit acknowledgement before copying.
- While an interrupted change waits for a decision, further changes, the Recycle Bin and update installation are refused. Search keeps working.
- An automatic update refused because of a running or interrupted change is tried again after the next start. If a change begins while the update helper is already running, the helper reports a failed update and that version needs installing from the window.
- The Recycle Bin rechecks each item itself, not the contents of a folder. Windows takes a path, so a replacement in the moment between the check and the move is not caught. Items on file systems without file IDs are not compared.
- Local tags store paths unencrypted under `%LOCALAPPDATA%\FFinder\Tools\tags` (16 MiB cap, 512 tags, 10,000 bindings, 200 ID-bound tagged searches). Tags follow verified FFinder renames/moves/undos; external moves require manual relinking in **Missing items**.
- Documents, pictures, archives and shortcuts are read in a separate process with low rights, one process, 128 MiB of memory and a time limit of 5 s for documents. It cannot write to your files. It is not cut off from the network and can read what your account can read. See [ADR 0015](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/adr/0015-isolated-extraction-and-local-search.md).
- **Text in documents**: many PDFs store text in a way that FFinder cannot read. Scanned, encrypted and some other PDFs show as **Empty** or **Encrypted**. PowerPoint files are read up to the first slide only, and Excel files only for shared text, not numbers or formulas. If only a part was read, FFinder says **No match in excerpt**.
- Folder comparison checks size and timestamp by default and labels equal sizes **Unverified** until **Verify bytes** runs. Directories with unreadable, excluded, or case-colliding entries are marked **Unknown** rather than missing.
- **Cleanup suggestions**: single-file Recycle Bin moves share Windows' documented path race between the final identity check and the shell call. Empty folders and build directories stay Reveal-only. Passive `.lnk` inspection checks only `DRIVE_FIXED` local targets without reparse ancestors; network, removable, optical, shell-ID-only, offline, and denied targets are marked **Unverifiable**. Per-card size estimates deduplicate hard links within each card and omit a combined total across overlapping cards.
- **Similar photos**: caps scans at 2,000 photos, 1,999,000 comparisons, and 32 cached `256×256` RGBA thumbnails (max `8 MiB` resident thumbnail pixels, cleared on close). Near-uniform images are suppressed, and EXIF-rotated images near the 64 MiB decoder allocation cap can hit the 128 MiB worker memory limit and skip cleanly. Similarity scores are estimates, never certainty.
- **Archives**: supports single-disk Stored/Deflate ZIP (read/write) and JAR (read-only) strictly `< 4 GiB`, central directory `<= 16 MiB`, `<= 4,096` entries per job, `<= 64` nesting depth, `4 GiB` expanded / `8 GiB` raw job budgets, and streaming deadlines (`10 s` CD parse, `30 s`/member, `120 s`/job or creation, `5 s` stall watchdog). Split, encrypted, ZIP64, trailing-data, overlapping, ambiguous non-UTF-8, symlink/special, and header-mismatched archives are rejected fail-closed; `.7z`, `.rar`, `.tar`, and nested archive opening are unsupported. Unsigned ZIP checksums do not prove authenticity. If ownership-checked cleanup detects a substituted or contaminated staging folder, it refuses recursive deletion and preserves the directory path for manual recovery.
- **Conversions**: transparent areas become white in a JPEG. FFmpeg, ImageMagick (also for HEIC), WinMerge and 7-Zip are planned as optional helpers, but are switched off and hidden, because their isolation is not good enough yet. See [ADR 0017](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/adr/0017-external-providers-and-quick-launcher.md).
- **Compact launcher**: it opens inside the FFinder window, not as a separate small window. It finds up to 500 apps from `Program Files` and Windows, and leaves out shortcuts with arguments and those that need an administrator. The calculator handles `+ - * /`, brackets and one unit conversion, with 12 digits.
- **AI clients (`ffinder mcp`)**:
  - The background program must already run. The server does not start it.
  - Files with more than one name (hard links), as in some `node_modules` folders, are left out of content searches and archive listings.
  - A request looks at the first 2,000 matches. If more exist, the answer says `truncated: true`. Narrow it with `within:` or `path:`. With one `--root`, only matches in that folder count. With several, matches elsewhere count too.
  - A folder whose exclusions cannot be read is left out, with a warning.
  - A request that is running cannot be cancelled.

## Security

- Results are not filtered by file permissions. Programs under the same Windows account can see all indexed names and paths. Use a standard account.
- There is no remote access.
- See the [security model](25_security_model.md) for the rest.

## Search

- The index covers names, folders, sizes and dates, not contents or properties such as a photo's camera. A preview and the file tools read files only when you start them. An AI client can read them only with `--allow-content`.
- Duplicate detection defaults to 1 MB and compares at most 100,000 candidates. It checks matching contents and file identities again after confirmation. A path could still change before Windows moves the file. The estimate of recoverable space is based on logical lengths.
- File changes are a limited record of watcher events. They can miss changes during downtime, overflow or a crash. Folder trends sample large indexed folders. Missing samples do not imply deletion. Both features start off and require a local profile.
- The window loads typed matches as you scroll. Traversed pages use memory until the query or index generation changes. Broad queries and typo correction can still take more than 100 ms.
- Document previews are excerpts. Complex, image-only or encrypted PDFs may have no readable text. Documents over 8 MiB, ZIP64 files and archives with over 4,096 entries are outside the preview limits.
- A preview shows a picture only if Windows can make one in a separate process. Other programs can add file types.
- `regex:` works on names and paths only, with patterns up to 128 bytes. Its time and memory use are not measured.
- The window saves its preferences under the current user profile. They include the last 200 files that were opened with FFinder, unless this is turned off. Searches are not recorded.

## Operations

- Machine-wide installation is disabled. FFinder works per Windows account, and accounts do not share lists of folders.
- The background server accepts four outstanding client jobs and reserves a control connection. Frame transfers remain serial with a 350 ms budget per frame. A stream of slow clients can delay requests. Folder removal builds its replacement generation in the background. The prior generation remains searchable until the change commits.
- The keyboard shortcut works only while the tray runs, and not if another program holds the same keys. If the icon is missing, open FFinder again.
- Checkpoint notification matching handles relative settings paths and ordinary Windows case differences. Short names, junction aliases and unusual case mappings can still produce unnecessary rescans. Avoid indexing the configuration directory through an alias.
- A support bundle holds a manifest, the state of the background program and the logs that you name. `diagnostics repair-plan` only suggests actions.
- Cached results may be stale until the change journal is read or a live scan completes. A single folder snapshot is limited to 512 MiB. An oversized snapshot can be skipped while memory search continues. Two million synthetic records and 100,001 real files were tested separately. Synthetic records do not establish performance on drives containing millions of files. Full overnight stability remains unverified.
- Update checks do not announce prereleases. Only the copy installed by the MSI can install updates. An update cannot finish while another FFinder window or command is running. The updater uses `curl.exe` from Windows, which does not read the Windows proxy settings, so checks can fail on networks that require a proxy.
