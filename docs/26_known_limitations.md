# Known Limitations

Status: pre-alpha release notes input

This document must be reviewed before publishing any release artifact.

## Packaging

- The unsigned portable ZIP includes the runtime DLLs. Verify the checksum before running it. Only per-user mode is supported. The per-user MSI is unsigned as well. Machine service installation and startup are disabled.
- Login startup is optional and applies to the current account. Shared root lists are not imported.

## Indexing And Freshness

- The service role watches configured folder roots with thread-hosted watchers. A file or folder that is created, changed, renamed or deleted is rechecked and published on its own, without scanning the rest of the root. A new or moved folder is read with everything inside it. On a large, busy drive, such a recheck waits nine times as long as the last one took, so rechecks use at most a tenth of the time and results can be a few seconds behind. When more than 8,192 paths wait, the deepest ones are grouped and their folders are read instead. About every five minutes, FFinder checks for missed changes. On drives with a change journal it reads the Windows change journal and lists only the folders that changed. A full scan replaces this check once a day, or when the journal cannot tell. Drives without a journal get a routine full scan about every 30 minutes. A start loads the saved index and reads the change journal the same way. It needs a full scan if saving is off, if the drive has no journal, if the journal no longer reaches back to the last saved position, or if the last full scan is more than a day old. Saved results are searchable meanwhile. FFinder saves that position about every 30 minutes, and a busy system drive can keep only a few hours of changes.
- Changes wait while any full scan is running or queued. Changed rows are listed after a root's other rows in typed search until its next full scan. With the disk cache enabled, a deleted name can stay in the cache file until the next full scan that finds changes.
- When a change cannot be applied safely, that one root gets a full scan. On a drive without a change journal, this covers watcher overflow, offline and online transitions and more than 16,384 waiting events. On a drive with a change journal, FFinder first asks the journal about such a change. On every drive it covers more than 8,192 waiting changes that have no common folder below the root, possible Windows short names such as `LONGFI~1.TXT` directly in the root, names that differ only by case, roots with include rules, and read errors other than denied access. When one changed path or a journal that no longer reaches back asks for such a scan, it can wait up to nine times as long as the last scan took, and at least five minutes after a failed scan. Other changes still go through. Changes to paths that Windows does not let FFinder read are skipped.
- The unified-shell clean-VM smoke (service startup, tray connect, HUD lifecycle, file-detection, authorized shutdown, restart recovery) has not been recorded yet; treat lifecycle claims as locally tested until that evidence exists.
- ReFS is classified as a USN-capable filesystem shape when `FILE_SUPPORTS_USN_JOURNAL` is present, but live ReFS enumeration and manual smoke verification are not implemented yet.
- A missing root can lose visible rows until recovery. Failed traversals retain previous rows. A 20,000,000-entry limit per root, a 64-level depth limit or the aggregate 768 MiB estimated index budget can yield partial results. The budget does not cap temporary memory or total working set.
- Live network-share and removable-drive behavior checks remain manual/deferred.

## File tools

These are in the source after 0.7.0 and in no release yet.

- Bulk rename and Move to work on single files on local NTFS volumes. Folders can be copied, not moved. Move to stays on one volume.
- Renaming 1,000 files took 27 s on the development PC, because every step is written to disk.
- A file that was replaced or deleted after an interruption cannot be recovered automatically. Export the record to see its names.
- Undo of the last rename is all or nothing: one edited file refuses it.
- A damaged saved-collections file cannot be reset from the window.
- Lock lookup shows only your own sign-in session, so service names rarely appear.
- A copy stopped by a crash can leave a `.ffinder-*.tmp` file in the destination folder.
- Copy to skips entries matching editable index exclusions for covering indexed roots and shows an excluded count and sample during review. If exclusions cannot be loaded or custom rules are present, review requires explicit acknowledgement before copying.
- Lock lookup can be cancelled cooperatively; Refresh stays disabled until the in-flight Windows Restart Manager call finishes.
- While an interrupted change waits for a decision, further changes, the Recycle Bin and update installation are refused. Search keeps working.
- An automatic update refused because of a running or interrupted change is tried again after the next start. If a change begins while the update helper is already running, the helper reports a failed update and that version needs installing from the window.
- The Recycle Bin rechecks each item itself, not the contents of a folder. Windows takes a path, so a replacement in the moment between the check and the move is not caught. Items on file systems without file IDs are not compared.
- Lock lookup can miss a program. No result does not prove that a file is free.
- Local tags store paths unencrypted under `%LOCALAPPDATA%\FFinder\Tools\tags` (16 MiB cap, 512 tags, 10,000 bindings, 200 ID-bound tagged searches). Tags follow verified FFinder renames/moves/undos; external moves require manual relinking in **Missing items**.
- Document content extraction runs in `ffinder.exe extract-worker` under a Low Mandatory Integrity Level (`S-1-16-4096`) `DISABLE_MAX_PRIVILEGE` restricted token, Job Object (1 active process, 128 MiB memory, kill-on-close, UI limits), 3-handle allowlist (`stdin`, `stdout`, `NUL stderr`), and a 5 s deadline. Low IL blocks writes and IPC to Medium-integrity objects; it does not yet enforce AppContainer/WFP network isolation or deny read access to user-readable files (`WRITE_RESTRICTED` with `S-1-5-12` fails `user32.dll` initialization `0xc0000142` in the unified GUI binary).
- PDF extraction covers literal `Tj`/`TJ` text operators in unfiltered or `FlateDecode` streams only (heuristic; image-only, encrypted, or CMap-encoded PDFs yield **Empty** or **Encrypted**; `/Encrypt` detection is heuristic). PPTX reads slide 1 only, XLSX reads shared strings only, and partial excerpts report **No match in excerpt**.
- Folder comparison checks size and timestamp by default and labels equal sizes **Unverified** until **Verify bytes** runs. Directories with unreadable, excluded, or case-colliding entries are marked **Unknown** rather than missing. External comparison viewers remain hidden until Milestone D provider validation is enabled.
- **Cleanup suggestions**: single-file Recycle Bin moves share Windows' documented path race between the final identity check and the shell call. Empty folders and build directories stay Reveal-only. Passive `.lnk` inspection checks only `DRIVE_FIXED` local targets without reparse ancestors; network, removable, optical, shell-ID-only, offline, and denied targets are marked **Unverifiable**. Per-card size estimates deduplicate hard links within each card and omit a combined total across overlapping cards.
- **Similar photos**: caps scans at 2,000 photos, 1,999,000 comparisons, and 32 cached `256×256` RGBA thumbnails (max `8 MiB` resident thumbnail pixels, cleared on close). Near-uniform images are suppressed, and EXIF-rotated images near the 64 MiB decoder allocation cap can hit the 128 MiB worker memory limit and skip cleanly. Similarity scores are estimates, never certainty.
- **Archives**: supports single-disk Stored/Deflate ZIP (read/write) and JAR (read-only) strictly `< 4 GiB`, central directory `<= 16 MiB`, `<= 4,096` entries per job, `<= 64` nesting depth, `4 GiB` expanded / `8 GiB` raw job budgets, and streaming deadlines (`10 s` CD parse, `30 s`/member, `120 s`/job or creation, `5 s` stall watchdog). Split, encrypted, ZIP64, trailing-data, overlapping, ambiguous non-UTF-8, symlink/special, and header-mismatched archives are rejected fail-closed; `.7z`, `.rar`, `.tar`, and nested archive opening are unsupported. Unsigned ZIP checksums do not prove authenticity. If ownership-checked cleanup detects a substituted or contaminated staging folder, it refuses recursive deletion and preserves the directory path for manual recovery.
- **Conversions and optional external providers**: built-in image and PDF conversions run inside the Low-IL worker (`OPCODE_IMAGE_CONVERT`, `OPCODE_IMAGES_TO_PDF`, `OPCODE_PDF_VERIFY`, JPEG matte fixed at `#FFFFFF` in the current UI). External provider isolation uses Low Mandatory Integrity Level (`S-1-16-4096`) + `DISABLE_MAX_PRIVILEGE` + Job Object (`KILL_ON_JOB_CLOSE`, 1 active process, 128 MiB memory, UI limits, minimal env, 3-handle allowlist, capped 64 KiB stdout/stderr pipes, watchdog reaping). That exercises crash/hang/stderr-flood/extra-file/Medium-IL-write blocks, but does **not** enforce AppContainer/WFP outbound network blocking or deny reads of user-readable files. Consequently, installed `C:\ffmpeg\bin\ffmpeg.exe` (`N-117704-gc845a07302-20241105`, GPLv3 static build with `schannel`/`libsrt`/`libssh`) passed its Low-IL probe but real FFmpeg presets remain **disabled and hidden** in the UI. `ImageMagick`/`HEIC`, `WinMerge`, and `7-Zip` are not installed on the development machine and remain **disabled and hidden**. Note: `allow_fixture_test: bool` exists on `ffinder_app::providers` solely for integration tests against the unshipped `fixtures/provider-fixture` binary; all shipping callers pass `false`.
- **Quick launcher and calculator**: the compact launcher is rendered as a modal inside the existing FFinder window (suppressing geometry observation/writes while open) rather than a separate borderless native window. Start menu enumeration walks `ProgramFiles`, `ProgramFiles(x86)`, and `SystemRoot\System32` (max depth 8, 500 entries balanced across roots, skipping reparse directories and rejecting `HasArguments`, `RunAsUser`, `ForceNoLinkInfo`, `HasExpString`, `HasDarwinID`, and `PreferEnvironmentPath`; `HasWorkingDir`/`HasIconLocation` are tolerated because activation spawns the `.exe` directly with zero arguments). Settings destinations are limited to a closed internal `ms-settings:` table launched via `%SystemRoot%\explorer.exe`. The local `=` calculator handles ASCII decimal arithmetic and one `value unit in unit` conversion up to 256 raw bytes, 16 nesting levels, and 12 significant decimal digits.
- Dragging from the shelf, Explorer paste, window switching, physical global hotkey toggling in compact mode at high DPI, launching real Start menu apps / Settings entries from the compact launcher, absent-provider clean-VM verification, behaviour with a second Windows account, a live OS-level stalled extraction worker hang, and recovery after a real power loss have not been checked by hand.

## Security

- ACL-aware search is not implemented.
- Processes under the same Windows account can see indexed filenames and paths. Use a standard account.
- No remote API is enabled.

## Search

- Search covers filename/path metadata first.
- Content indexing and property extraction are not part of the MVP. A preview and the duplicate search read files only when the user starts them.
- Duplicate detection defaults to 1 MB and compares at most 100,000 candidates. It checks matching contents and file identities again after confirmation. A path could still change before Windows moves the file. The estimate of recoverable space is based on logical lengths.
- File changes are a limited record of watcher events. They can miss changes during downtime, overflow or a crash. Folder trends sample large indexed folders. Missing samples do not imply deletion. Both features start off and require a local profile.
- The GUI fetches typed matches as you scroll. Traversed pages use memory until the query or index generation changes. Broad queries and typo correction can still take more than 100 ms.
- Document previews are excerpts. Complex, image-only or encrypted PDFs may have no readable text. Documents over 8 MiB, ZIP64 files and archives with over 4,096 entries are outside the preview limits.
- A preview shows a picture only if Windows can make one in a separate process. Other programs can add file types.
- Regex mode is available only for bounded filename/path metadata matching. It has parser/evaluator tests and deterministic operation-count gates, but no wall-clock latency or memory budget claims yet.
- The GUI saves its preferences under the current user profile. They include the last 200 files that were opened with FFinder, unless this is turned off. Searches are not recorded.

## Operations

- Clean-machine startup, two-account isolation, upgrade and rollback still need release evidence.
- The background server accepts four outstanding client jobs and reserves a control connection. Frame transfers remain serial with a 350 ms budget per frame. A stream of slow clients can delay requests. Folder removal builds its replacement generation in the background. The prior generation remains searchable until the change commits.
- The keyboard shortcut works only while the tray runs, and not if another program holds the same keys. Open the executable again to restore the HUD if the icon is hidden. After prolonged Explorer downtime, the fallback window may ask you to restart the tray.
- Checkpoint notification matching handles relative settings paths and ordinary Windows case differences. Short names, junction aliases and unusual case mappings can still produce unnecessary rescans. Avoid indexing the configuration directory through an alias.
- Diagnostic bundle export writes a manifest, service-state JSON snapshot, and optional explicit `--include-log` files only. Logs are not discovered automatically; search results and profile data are not captured.
- `diagnostics repair-plan` is read-only action planning only. It does not execute rebuilds, scans, or index repair.
- Cached results may be stale until the change journal is read or a live scan completes. A single folder snapshot is limited to 512 MiB. An oversized snapshot can be skipped while memory search continues. Two million synthetic records and 100,001 real files were tested separately. Synthetic records do not establish performance on drives containing millions of files. Full overnight stability remains unverified.
- Alpha issue triage is currently a local CLI scaffold. It does not integrate with GitHub or any external tracker and does not automatically generate regression tests.
- Public release artifacts must remain draft/manual-review artifacts until the release checklist is complete.
- Update checks do not announce prereleases. Only the copy installed by the MSI can install updates. An update cannot finish while another FFinder window or command is running. The updater uses `curl.exe` from Windows, which does not read the Windows proxy settings, so checks can fail on networks that require a proxy.
