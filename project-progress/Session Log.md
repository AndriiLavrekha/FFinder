---
project: FFinder
updated: 2026-12-30
---

# Session Log

## 2026-12-30 - Read-Only API Facade & Stdio MCP Server (Option A)

- ADR 0018 & spec (`2235e19`): Added `docs/adr/0018-read-only-api-and-mcp-server.md` and `docs/superpowers/specs/2026-12-30-mcp-and-api-design.md`.
- Implemented `crates/ffinder-api` (`#![forbid(unsafe_code)]`, 5 unit tests): `ApiPolicy`, `normalize_local_root`, `path_within_root`, `escape_display`, bounded UTF-8/UTF-16 & extracted-text scanning, authoritative post-IPC `--root` containment, `preferred: []`, opt-in capability gates, exclusion checks, and zero mutating operations.
- Implemented `crates/ffinder-mcp` (`#![forbid(unsafe_code)]`, 4 unit tests): synchronous newline-delimited JSON-RPC 2.0 `stdio` server (`256 KiB` line cap with drain, `2025-06-18` / `2025-03-26` / `2024-11-05`, read-only annotations, strict `additionalProperties: false` schemas, hidden disabled opt-in tools, silent notifications).
- Wired `AppRole::Mcp` (`crates/ffinder-app/src/mcp.rs`, zero new `unsafe`): validates `--root` via `checked::pin_directory` + `!checked::in_private_data`, reuses IPC 9 without auto-spawning the service, reuses A2/B3/C3/`TrustedStore::tags(None)`. Added `role_dispatch` test (8/8) and real child-process `tests/mcp_stdio.rs` (2/2).
- Added `serde_json = "1.0.157"` (`MIT OR Apache-2.0`; transitive `zmij = "1.0.23"` MIT, `itoa = "1.0.19"` MIT OR Apache-2.0). Updated `docs/21_user_guide.md` and `docs/26_known_limitations.md`.
- Verified: `scripts/verify-rust.ps1` (**881 passed; 0 failed; 15 ignored across 94 suites**), `scripts/test-release-packaging.ps1` passed.
- Independent review (`0da88802-de5f-4710-b95f-94c948dace5e`): Reported 0 Critical, 1 High, 4 Medium, 9 Low. Fixed H1 (fail-closed `ExclusionState` skipping candidates under errored/custom/unparseable `FolderExclusions` roots), M1 (binary-skip byte accounting + no double-counting in `search_content`), M2 (`checked::unique` hard-link containment in `WindowsLocalToolHost`), M3 (`TrustedStore::open_existing` + `access_tags_read_only` with zero dir/lock creation), M4 (lookahead pagination across private-data rows in `search_files`), plus L1–L8 (`find_match_char_pos`, disabled-tool gate before arg parsing, `paths.len()` / total candidate cap, CRLF-safe `read_bounded_line` + `InvalidUtf8 -> -32700`, string/number `id` validation, `saturating_add` + single `TagCatalog` load + raw-path sort, `index_status` root error propagation + `excerpt_truncated = content_truncated`, schema default clamp, docs & ADR 0018 updates). Re-verified: `scripts/verify-rust.ps1` (**882 passed; 0 failed; 15 ignored across 94 suites**), `scripts/test-release-packaging.ps1` passed, `git diff --check 2deee1a` clean (`1d96b9b`). Re-review verdict: **PASS** (0 Critical, 0 High, 0 Medium, 1 pre-existing informational lockfile note L9).

## 2026-12-30 - Milestone D (D1, D2, D3, D4)

- Pre-D (`4242885`): Added ADR 0017, excluded `fixtures/provider-fixture` from the shipping Cargo workspace, added pure `#![forbid(unsafe_code)]` FIPS 180-4 SHA-256 + `FFPRV\0\x01` store (`user-profile/src/providers.rs`), and `FFLNC\0\x01` launcher mode store (`user-profile/src/launcher.rs`). Zero new crate dependencies.
- D1 & D2 (`5599f4b`): Built unshipped adversarial `fixtures/provider-fixture`, Low-IL + Job Object provider runner (`providers.rs`), built-in isolated image/PDF conversion opcodes (`OPCODE_IMAGE_CONVERT = 7`, `OPCODE_IMAGES_TO_PDF = 8`, `OPCODE_PDF_VERIFY = 9`), `conversion.rs` review modal, literal argv external handoffs, `tests/conversion.rs` (3/3), and `C:\ffmpeg\bin\ffmpeg.exe` Low-IL probe (real FFmpeg/ImageMagick/HEIC/WinMerge/7-Zip remain disabled and hidden).
- D3 & D4 (`2378b29`): Added bounded local `=` calculator (`expressions.rs`), lazy Start menu enumeration + closed `ms-settings:` table + `MZ` Reveal-by-default classifier (`launch_targets.rs`), compact launcher modal (`launcher.rs`) with bounded async IPC file search (`preferred: Vec::new()`, one outstanding request per source, max 8 rows/group), `open_query_in_tab`, `ShortcutPressed` vs `ShowHud` routing (`tray_app.rs`), `Shortcut opens:` Settings toggle (`shortcut.rs`), auto-building `provider-fixture` in `tests/conversion.rs`, and 3×2,000-input bounded fuzz batches (`expressions`, `local`, `ZIP`/`.lnk`).
- Independent review (`561c2325-ba9b-487d-abdd-d41ea047e914`): Reported 0 Critical, 1 High, 11 Medium, 9 Low. Fixed H1 (`%SystemRoot%\explorer.exe` resolution), M1 (restored strict `FILE_SHARE_READ` on `create_stage_file_relative` + added `create_zoned_stage_file_relative` writing `:Zone.Identifier:$DATA` before payload), M2 (highest parsed `ZoneId` across all PDF inputs), M3 (incremental batch budget before reading PDF inputs), M4 (strict `approval.path` + interior `\0` rejection), M5 (throttled + post-exit `approval_revision` recheck failing closed + drop `job` before wait), M6 (single-handle no-reparse `verify_single_scratch_output`), M7 (`parse_lnk_for_launch` rejects `0x100`/`0x200`/`0x1000`/`0x0200_0000` + ADR 0017 note for `0x10`/`0x40`), M8 (Full search button never forwards `=` expressions), M9 (gated `observe_window_geometry` and `drive_layout_save` while launcher open), M10 (`shortcut.rs` calls `shortcut_mode()`), M11 (disk-read recent consent on open and activation), plus L1, L2, L4–L9 (`c789209`; `verify-rust.ps1`: 869 passed, 0 failed, 15 ignored across 89 suites; `test-release-packaging.ps1` passed; `git diff --check d3bc055` clean). Re-review verdict: **PASS** (0 Critical, 0 High, 0 Medium, 4 minor non-blocking Low notes).

## 2026-12-30 - Milestone C (C1, C2, C3, C4)

- Pre-C + C1 (`6f76e0a`): Added ADR 0016, ADR 0013 amendment, `crc32fast = "1.5.0"` and minimal-feature `image = "0.25.9"`, passive `.lnk` worker parser (`OPCODE_LNK = 2`, `lnk.rs`), and six-card cleanup suggestions (`cleanup.rs`, Reveal-only empty/build dirs, single-file Recycle Bin).
- C2 + C1 hardening (`3165720`): Added `DRIVE_FIXED`-only + reparse-ancestor checks in `lnk.rs`, per-card hard-link dedup and active exclusion loading in `cleanup.rs`, and `similar.rs` (`OPCODE_IMAGE_FINGERPRINT = 3`, EXIF orientation, 9×8 dHash, non-chaining frozen representative grouping, `<= 32` cached thumbnails = `8 MiB`, background recycle job, per-item keeper revalidation, expanded fixture pack).
- C3 (`175e755`): Added `run_streaming_worker` (`OPCODE_ZIP_INSPECT = 4`, `OPCODE_ZIP_VERIFY = 5`, Low-IL + Job Object + watchdog deadlines), strict `ReadRange` single-disk ZIP/JAR parser and streaming `crc32fast` verifier (`archives.rs`), and GUI inspector / member-name search with BiDi/control escaping and `(FileStamp, ordinal)` row identity.
- C4 (`7822219`): Added `OPCODE_ZIP_EXTRACT_MEMBER = 6`, host-owned write-plan validator, reviewed ZIP creation (`120 s` deadline, manifest + CRC32 verification), safe extraction with handle-relative `:Zone.Identifier:$DATA` propagation, identity-verified manifest check, atomic no-replace publish, ownership-checked cleanup, and `tests/archive_safety.rs`.
- Independent review (`694f32e3-909d-4616-8819-5de91df32780`): Reported 0 Critical, 2 High, 7 Medium, 9 Low. Fixed H1 (handle-relative `read_zone_identifier`), H2 (pinned-parent `create_stage_file_relative` + `delete_by_handle`, zero drop/reopen), M1 (handle-based `safe_cleanup_staging_tree`), M2 (live identity + `NumberOfLinks == 1` in `verify_staging_tree_manifest_checked`), M3 (pass reviewed `FileStamp` identity directly to `recycle`), M4 (bound `FRAME_PROGRESS` and reject empty chunks/zero reads in `run_streaming_worker`), M5 (Darwin/Unix non-DOS `version_made_by` symlink check), M6 (`similar.rs` active exclusions + `is_protected_path`), M7 (sanitized Milestone C error messages), and L2–L9.

## 2026-12-30 - Milestone B (B1, B2, B3, B4)

- Pre-B: Added ADR 0015, updated `docs/16_unsafe_code_policy.md` and ADR 0013, and added the 0.8.0 B3 promotion plan.
- B1 (`780958a`): Added `query-engine` local query split (`tag:`/`content:`), `ipc` server process continuity lookup (`ServerIdentity`), and `candidates.rs` IPC 9 paging/consent collector.
- B2 (`3dd0c09`): Added independent `FFTAG\0\x01` tag catalog under `TrustedStore`, NTFS case-folded path bindings, ID-bound tagged smart folders retaining IDs across tab switches, typo consent replay, `Current query` write-authorization guard checking service health and volume freshness.
- B3 (`a6bd0a9`): Added `extract-worker` role, Low-IL (`S-1-16-4096`) `DISABLE_MAX_PRIVILEGE` restricted worker (`Job Object`, 128 MiB, 5 s deadline, 3-handle allowlist `[stdin, stdout, NUL stderr]`, `TerminateJobObject` + `TerminateProcess` fallback + bounded reaping), A2 `open_verified_read`/`stamp_open`, streaming UTF-8/UTF-16 content scanner (`content.rs`), and combined `tag:` + metadata + `content:` explicit-Start manifest flow.
- B4 (`fc784ba`): Added A4 no-replace `write_new_report`, `compare.rs` with pinned `list_verified_dir`, bounded text diff, 4 GiB byte verification, background cancellable copy/refresh, directional no-overwrite copy, and UTF-8 JSON report export.
- Independent review (`3893a74a-2c3a-4c04-8c71-7fa81c49258d`): Fixed all 19 initial findings plus 2 blocking re-review catches (contiguous aligned `TOKEN_MANDATORY_LABEL` buffer removing stack over-read UB; matching folders reported `Unverified` instead of `Equal`); final re-check reported 0 Critical/High/Medium findings remaining. Note: `WRITE_RESTRICTED` with `S-1-5-12` fails `user32.dll` init (`0xc0000142`) in the unified GUI binary, documented honestly in ADR 0015 and known limitations.

## 2026-12-30 - Milestone A gaps (Phase 0)

- Added empty-selection scope picker in Tools (`Ctrl+K`) offering shelf items (respecting focused scope) or a validated local folder for **Copy to…**, without widening to search results.
- Added cooperative cancellation to Restart Manager lock lookup with session cleanup and cross-reopen in-flight gating.
- Applied index exclusions to **Copy to…** via shared `ffinder-folder-index::parse_exclusions` and `path_matches_exclusions`, with covering-root lookup (ancestor and nested), explicit warning acknowledgement, and v1 byte-compatible non-Copy recovery records.
- Added junction, denied-open (error 32 and error 5 with ACL reset), offline/placeholder attribute, chunk-2 full-disk copy, and initial + mid-run `FinalIntent` full-disk recovery tests.
- Fixed all findings from independent sub-agent review (`813 passed; 0 failed; 15 ignored`, packaging + MSI assertions + `git diff --check` passed).

## 2026-12-23 - Restart without a full scan

- The saved index holds the journal position and is kept for partly readable drives too. Changes go to a second small file about every 30 minutes (ADR 0011).
- Real drives: first start 138 s, restarts after a hard stop 6 s until everything is searchable, 7 to 8 s until the two large drives are checked. Memory peaks at 1.2 GB while loading and settles at about 560 MB.
- One host test failed once with "Access is denied" while moving a folder from outside the watched root. It passed 12 of 12 repeats. That step now retries like the one after it.
- 606 tests passed, 12 ignored, plus two large index benchmarks and packaging. Not run: a start right after a reboot, an expired journal on a real drive, the daily scan, endurance.

## 2026-12-23 One-line install

- Added `scripts/install.ps1`, a one-line command in the README and a CI step that runs the script on a clean runner.
- It stays a per-user background process. The machine-wide Windows service remains disabled.
- The first real run failed with Windows Installer code 1603: 0.4.4 was already installed from the updater's `update.msi`, and Windows Installer looks for that name. The script now skips the package when the same version is installed.
- Passed on this PC: fresh install, upgrade from a running 0.4.3, same version again, refusal of a damaged download and of a running portable copy, and the packaging check.

## 2026-12-23 Release 0.4.5

- Pushed `cdf60e9` to public `main` and to `release/0.4.0` in the private archive. The GitHub check passed, including the one-line install on a clean runner.
- The user signed 0.4.5. It is public and the latest release. Downloaded files match their checksums and the signature is valid.

## 2026-12-23 Window redesign

- New look and layout for search, settings, setup and index status. See `docs/19_gui_mvp.md`.
- Queries gained file categories, extension lists and size units.
- The longest category list took 91 ms over two million names in a release build.
- 614 tests, clippy and the packaging check pass. Not pushed or released.

## 2026-12-23 Release 0.4.6

- The first signed build was not published, because the GitHub check failed on a new Rust 1.100 warning. Fixed, rebuilt and signed again.
- 0.4.6 is public and the latest release. Downloaded files match their checksums and the signature is valid.

## 2026-12-23 Best matches first and keyboard shortcut

- New order `Relevance` in the query engine and IPC protocol 7. The CLI keeps path order.
- Shortcut through `RegisterHotKey` on the tray thread, see the amendment in ADR 0005. It needs two of Ctrl, Alt and Shift, so that keys such as Ctrl+C stay free.
- Best match over two million names: 166 ms for one letter, 284 ms for two words, 33 ms for a filter only.
- Not tested: the shortcut in the running app, because the user's FFinder was in use. Not pushed or released.

## 2026-12-23 New logo

- Original drawing: a lens whose result rows form an F, with the best match in yellow. `assets/ffinder.svg` is the source from 32 pixels up, `assets/ffinder-small.svg` below.
- `ffinder.ico` and `ffinder.png` were rendered from both. `assets/social-preview.png` must be uploaded by hand in the GitHub repository settings.

## 2026-12-24 Release 0.5.0

- Pushed `fc918e9` to public `main` and to `release/0.4.0` in the private archive. The GitHub check passed.
- The user signed 0.5.0. It is public and the latest release. Downloaded files match their checksums and the signature is valid.
- The packaged program was not run live before the release, because the user's FFinder was in use.

## 2026-12-24 Useful type column

- Type shows the category and extension, and sorting follows that text. The Location column is removed. Old profiles still load, and a saved type column gets wider.
- `SortField::Source` stays in the IPC protocol so that the numbers of the other orders do not change.
- Sorting two million matches by type took 5.3 s at first, because every comparison worked out the type again. Values are now read once per row: 0.48 s.

## 2026-12-24 Processor use and folder sizes

- Cause 1: every batch of changed paths looks through all rows of the drive, 90 to 200 ms on C:, and the next batch started at once. A pause of nine times that duration now follows.
- Cause 2: one unreadable path in a batch of 953 discarded the batch and started a full scan with about three cores. Such a batch now asks the change journal. A scan after a failed journal check waits its turn.
- Measured side by side on copies of the real C: index for 55 seconds: 9 to 177 CPU seconds before, 3.7 after.
- Folder sizes are added up from the folder tree and joined with recent changes. They drive the Size column, sorting and `size:`. The random edit test found a wrong size for folders known to only one of the two layers, which is fixed.
- 627 tests, clippy with Rust 1.96 and 1.100.1, and the packaging check pass. The window was not checked in screenshots. Not pushed or released.

## 2026-12-24 Release 0.5.1

- The user signed 0.5.1, built from `86c56cd`. It is public. Downloaded files match their checksums and the signature is valid.

## 2026-12-24 Eight features for 0.6.0

- File actions, disk space page, duplicate search, preview, typo correction, everyday filters, opened files first, and an earlier save of the journal position.
- Pictures come from the Windows thumbnail service in a separate process, without its cache. This avoids a picture decoder in FFinder.
- Duplicates need no hash library. A quick value of both ends sorts out most files, then every byte is compared. Hard links and files that are only online are skipped.
- The first draft of the disk space page offered the Recycle Bin for a whole drive. It no longer does.
- Not tested: dragging with a mouse, pasting copied files, and a duplicate search over a real drive.

## 2026-12-24 Release 0.6.0

- Pushed `47cffc8` to public `main` and to `release/0.4.0` in the private archive. The GitHub check passed.
- The user signed 0.6.0. It is public and the latest release. Downloaded files match their checksums and the signature is valid.
- The packaged program was not run live before the release, because the user's FFinder was in use.

## 2026-12-24 Disk space map

- The user asked for a map of the used space and a switch between the views. The map asks for everything of at least 1/20,000 of the space inside a folder, in at most about 4,000 rows for each location. One page takes 80 ms on two million made-up files.
- Found in a screenshot: every save of the settings went back to the search page, because the profile does not know the disk space page. Release 0.6.0 has this fault, for example after opening a file or resizing the window there.
- Two tests failed now and then. Windows lists the new time of a folder up to a second late, which looked like a difference between scans. A pipe helper gave up after one second. Both tests are fixed; the program was right.
- All tests, clippy with Rust 1.96 and 1.100.1, and the packaging check pass. The map was not tried with a real drive.

## 2026-12-24 Review of all code

The user asked for a review of the whole program. Fixed, with a test for each unless noted:

- Hiding every result column ended the window, and again at every start. The last column now stays, and such a profile is repaired.
- `modified:` with ten bytes of other letters, such as three euro signs and an x, made the query parser panic inside the background program.
- On the disk space page, a double-click on a folder could open a file inside it, because the second click hit the new list.
- Explorer splits paths at commas, so files such as `a,b.txt` did not open. Only the quoting is tested, Explorer was not started.
- `-"two words"` and `-path:"two words"` were split at the space. `type:`, `size:` and `modified:` now accept quotes.
- `ffinder folders add` accepted overlapping locations, which listed files twice. Saved overlapping locations stay as they are.
- Totals of folders and locations with more than about 400 items were shown as complete, and shares on the map could be too high.
- The map went blank while the same place was read again (the visible effect was not tested in the window). The preview showed a broken letter at its size limit. The map counted locations from its own tree.

Checked and not a fault: clients that keep their connection open do not end the background program. A test with 12 clients stays.

All tests, clippy with Rust 1.96 and 1.100.1, and the packaging check pass. Not read: the Windows service runtime that this release does not use, `package-release.ps1`, `theme.rs`, and older scaffolding in `core-model`, `index-store` and `v2-advanced`.

## 2026-12-24 Release 0.6.1

- Pushed `d5608dc` to public `main` and to `release/0.4.0` in the private archive. The GitHub check passed.
- The user signed 0.6.1. It is public and the latest release. Downloaded files match their checksums and the signature is valid.
- The packaged program was not run live before the release.

## 2026-12-26 08:57 Windows sign-in settings

- Added Off, Open the search window and Run in the background in both Settings windows. The MSI and portable startup commands remain separate. The PowerShell script respects existing startup choices on upgrades.
- `scripts/verify-rust.ps1` passed twice with 678 active tests and 14 ignored. The narrow Settings test passed 15 repeated runs. Portable tests used temporary registry values. Packaging passed, including upgrade preflight. The 0.6.3 MSI passed as a legacy upgrade source. Simulated script checks covered fresh installation, upgrade and same-version runs.
- No live installation, sign-out or release. Check sign-in behavior in an isolated session before publishing.

## 2026-12-24 Bright colors and a kept map

- The user found the map not colorful enough, and noticed that it was read again at every visit.
- Large files and folders now have full colors, small ones softer. A folder has the color of the type that fills most of it. Bars are red and sit below the text.
- The page keeps the last 9 places in memory for an hour, or a minute if a location was still being scanned. It shows the time of the reading. Refresh, recycling and changed locations read again. A closed FFinder forgets them.
- The layout of the map is only computed when its contents or the window size change.
- The type colors cannot all be told apart by color-blind users. Names on large rectangles, the line below the map and the bars help.
- All tests, clippy with Rust 1.96 and 1.100.1, and the packaging check pass. The load on a real drive was not measured.

## 2026-12-24 Release 0.6.2

- Pushed `d4452b8` to public `main` and to `release/0.4.0` in the private archive. The GitHub check passed.
- The user signed 0.6.2. It is public and the latest release. Downloaded files match their checksums and the signature is valid.
- The packaged program was not run live before the release.

## 2026-12-24 A map without grey areas

- The user found the map mostly grey. A read-only measurement of the running index showed why: listed files covered 23 to 52 % of each drive, the rest stayed empty, and most of the listed bytes were virtual disks, libraries and build files, which counted as other files.
- The map now asks for folders and files separately, at most about 1,000 of each per location, with a lower limit for files. Space of smaller files is a soft block in the color of its folder. The map knows more file types than the `type:` filter of the search; the filter did not change.
- Labels show sizes. A folder below 48 points is one block.
- Checked in screenshots with the sizes of the real index and names replaced by numbers.
- All tests, clippy with Rust 1.96 and 1.100.1, and the packaging check pass.

## 2026-12-24 Release 0.6.3

- Pushed `b5471b0` to public `main` and to `release/0.4.0` in the private archive. The GitHub check passed.
- The user signed 0.6.3. It is public and the latest release. Downloaded files match their checksums and the signature is valid.
- The packaged program was not run live before the release.

## 2026-12-26 09:05 Improvement review

Reviewed startup, search, saved searches, disk maps and duplicate cleanup. Recommended fixing the latest-release CI command assertion and checking both copies after duplicate cleanup confirmation. Performance candidates include avoiding redundant scans on volumes without journals and reusing work as a query narrows. No application changes or new timings.

## 2026-12-26 12:05 0.7.0 release candidate

- The user approved the full design, implementation and parallel work. File activity lasts up to seven days. Folder trends last up to 30. Both require separate consent and can be cleared.
- Integrated search improvements, tabs, visual filters, smart folders, pins, Explorer, startup, indexing controls, lower memory restoration, storage insights, previews, duplicate safety and cross-window privacy fixes. See [measurements](../docs/51_070_verification.md).
- 737 active tests passed, 14 ignored. The initial local crash-recovery readiness failure was corrected in the test harness. Rust 1.101 Clippy found a misplaced test module on CI. Moved only that module. The local workspace, packaging and [final CI run](https://github.com/AndriiLavrekha/FFinder/actions/runs/51938057466) passed. Public main ends at `103b661`.
- Four draft assets verified against the files in `artifacts/0.7.0`. MSI SHA-256 `b75b72a3c1d478a4b6ac3198e6603180c580ab386f8f09e908c4f78cbe3fe30f`. Await the publisher's detached signature. No live upgrade, sign-out or reboot.

## 2026-12-26 12:47 Release 0.7.0

Ran the signing script at the user's request. Verified the detached MSI signature and uploaded it to the existing draft. Published v0.7.0 as latest and confirmed the tag points to `103b661`. Downloaded all five public assets and verified the hashes, checksums and trusted comment `FFinder 0.7.0 windows-x64` against the built-in public key.

## 2026-12-26 19:24 Local verification

GitHub confirmed Actions disabled for the public repository. Both workflow files remain for later reactivation. Local packaging, formatting, strict Clippy and the full test rerun passed (737 passed, 14 ignored). The first run timed out at the folder rename in `file_and_folder_edits_are_published_by_the_wake_signal_without_a_full_scan`. It passed in isolation and on the full rerun without edits.

## 2026-12-28 18:01 File tools design and independent review

- Drafted ten tools, a shared Tools entry and Ctrl+K, and 18 tasks in four milestones. Commit `6e8fdbc` preceded the independent review.
- The reviewer corrected 12 findings in the documents. Commit `2be447f` contains the corrections and [review record](../docs/superpowers/plans/2026-12-28-file-tools/review.md). Both commits are local.
- Verified 127 local references including 22 anchors, the tool-to-task mapping, package/test targets and whitespace. No application changes, Rust run or release. A1 is the proposed first implementation step.

## 2026-12-29 18:11 Milestone A paused

The user requested an immediate wrap-up. Stopped the workers and preserved the uncommitted Tools, shelf, lock lookup, rename, recovery and transfer edits. See the [implementation checkpoint](../docs/superpowers/plans/2026-12-28-file-tools/a-operations.md#implementation-checkpoint--29-december-2026).

The earlier GUI run had 129 passes, one failure at 200% scale and one ignored test. The Tools button moved afterward. The integrated app run had 37 passes, four failures and three ignored tests. Copy staging, cyclic rename and interruption recovery remain unverified. No push or release in this session. Keep GitHub Actions disabled.

## 2026-12-29 Milestone A finished and pushed

- Copy staging: Rust refuses `create_new` without `write(true)`.
- Cycle and recovery: NTFS name tunneling changed creation times. They are restored after each rename; only Finish and Restore accept a difference.
- An update refused by a pending change is retried after the next start.
- Recycle Bin: dropped the new type checks that refused items 0.7.0 accepted.
- 786 tests passed, 15 ignored. Packaging and diff checks passed. Actions stays disabled. No release.
- Not run: physical GUI, second account, Recycle Bin and tray tests, independent review of the code.

## 2026-12-29 Independent review and fixes

- A review agent found three blockers: recovery could leave files stuck under temporary names, two rename fields lost focus after one letter, and the dialog shrank. All reproduced as tests and fixed.
- Also fixed: occupants only are staged, record file retries, Recycle Bin and updates without a private store, temporary path length, a backdrop click discarding names, names such as straße and strasse, startup notice while busy.
- 801 tests passed, 15 ignored.
- A second review pass found no data loss and five smaller faults, all fixed: the store fallback for Recycle Bin and updates, recovery report wording, keyboard focus in the rename editor, deep folders, names such as ß.

## 2026-12-29: Recycle Bin identity recheck

Recycle Bin refuses the batch if an item was replaced after the question. `verify-rust.ps1` passed (802 tests, 15 ignored); ignored Recycle Bin test passed. Committed and pushed as source. Not reviewed by a second agent.
