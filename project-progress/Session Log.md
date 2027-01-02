---
project: FFinder
updated: 2026-12-30
---

# Session Log

## 2026-12-24 Release 0.6.1

- Pushed `d5608dc` to public `main` and to `release/0.4.0` in the private archive. The GitHub check passed.
- The user signed 0.6.1. It is public and the latest release. Downloaded files match their checksums and the signature is valid.
- The packaged program was not run live before the release.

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

## 2026-12-26 08:57 Windows sign-in settings

- Added Off, Open the search window and Run in the background in both Settings windows. The MSI and portable startup commands remain separate. The PowerShell script respects existing startup choices on upgrades.
- `scripts/verify-rust.ps1` passed twice with 678 active tests and 14 ignored. The narrow Settings test passed 15 repeated runs. Portable tests used temporary registry values. Packaging passed, including upgrade preflight. The 0.6.3 MSI passed as a legacy upgrade source. Simulated script checks covered fresh installation, upgrade and same-version runs.
- No live installation, sign-out or release. Check sign-in behavior in an isolated session before publishing.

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

## 2026-12-29 18:11 Milestone A paused

The user requested an immediate wrap-up. Stopped the workers and preserved the uncommitted Tools, shelf, lock lookup, rename, recovery and transfer edits. See the [implementation checkpoint](../docs/superpowers/plans/2026-12-28-file-tools/a-operations.md#implementation-checkpoint--29-december-2026).

The earlier GUI run had 129 passes, one failure at 200% scale and one ignored test. The Tools button moved afterward. The integrated app run had 37 passes, four failures and three ignored tests. Copy staging, cyclic rename and interruption recovery remain unverified. No push or release in this session. Keep GitHub Actions disabled.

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

## 2026-12-30 23:10 Performance comparison and tray test

- Compared `826bcdf` with 0.7.0 (`103b661`): one warm-up and five alternating trials each, two million synthetic rows and a 60 s service workload. All runs passed and no limit was crossed. Selective search p95 rose from 62.3 to 68.2 ms, with ranges that do not overlap. Cause not confirmed.
- The ignored tray test passed interactively.
- Details and gaps in [0.8.0 local qualification](../docs/52_080_verification.md). No code change, commit, push or release.

## 2026-12-31 00:40 0.8.0 release candidate

- Wrote the release notes. Updated README, user guide, known limitations and the security model.
- `ffinder mcp` reported version 0.0.0 in the packaged program. It now uses `FFINDER_VERSION`, checked by `mcp_stdio`.
- 882 tests passed, 15 ignored. `live_edits_scan_watch_remove_and_reuse_a_root_without_restart` failed once with a pipe `FrameTimeout` while a release build ran beside it. It passed in the full rerun and three repeats. Do not build while the service tests run.
- Built `artifacts/0.8.0`. MSI SHA-256 `f1245af1937d9d76553a286eb7576896c2d7088e75f378347d35cf04accebbee`. No signature, push, tag or release.

## 2026-12-31 09:43 0.8.0 published

- The publisher signed the MSI. Pushed `188983f` to public `main`, tagged `v0.8.0` and published five files as the latest release.
- Draft files matched the local build. Public downloads passed the checksums and the update signature.
- The upgrade of an installed copy is still to be confirmed by the user.

## 2026-12-31 09:51 0.8.0 upgrade confirmed

- The user updated their installed copy to 0.8.0 and reported that it worked. Details such as kept settings were not reported separately.

## 2026-12-31 10:11 Documentation rewrite

- Rewrote README, user guide, troubleshooting, administration, CLI reference, limitations, security, contributing, release process, checklist and the index. Historical reports only got repaired links or a note.
- Fixed false statements: a `name:` example that fails, missing watchers, no MSI, an `ffinder-gui.exe`, wrong menu labels, no supported release.
- The screenshots come from the real window code with an isolated profile, a private pipe and invented files.
- All links resolve and the packaging test passed. No code changed. The 0.8.0 packages still hold the older documents.

## 2026-12-31 12:58 Folder status and 0.8.1

- Every folder was reported as `stale`, so the window never said "Up to date" and **Use current query** always refused. `ServiceCore::is_current` now reports `fresh` after a complete scan, with a working watcher and without open scans or checks for missed changes. Without a watcher it stays `stale`.
- Whole drives end with partial coverage for a standard account. The window calls that **Partly indexed**. **Use current query** still refuses there, on purpose.
- `ffinder --version` and `-V` print the version. An unknown command lists all commands.
- Clippy, 885 tests (15 ignored) and the packaging test passed. The unit test fails without the watcher rule and without the fix. The host test uses a real folder and watcher.
- Building all tests with every processor thread ran out of memory while linking (LNK1102). `-j 4` works.

## 2026-12-31 13:32 Release 0.8.1

- The publisher signed the MSI in their own window. The signature matches the update key.
- The five draft files equaled the local build. After publishing, downloads without an account passed checksums and signature, and the public ZIP passed the smoke test.
- The window was checked off-screen with invented folders: **Up to date**, **Partly indexed** and **Offline** appear as intended.
- The check behind **Use current query** ran against the real service. It accepted a complete folder and refused with a partly readable one. The button itself was not clicked.
- Not tested: updating an installed 0.8.0.

## 2026-12-31 14:53 MCP server tested with a real client

- `search_files`, and `search_content` with a `query`, never returned anything from a real index in 0.8.0 and 0.8.1. The service answers with `/`, and `normalize_local_root` refused that. The unit tests used invented rows with `\`. The smoke test before both releases only looked for the search word in the reply, and the reply repeats the query.
- Fixed: `/` is accepted and turned into `\`. With one `--root`, the query also gets `within:`, because a call looks at only the first 2,000 matches. A drive that holds FFinder's private data is listed again. `search_content` says when files are left. An empty query lists the root, or is refused with a clear message if there is no single root.
- New end-to-end test with a real private service and 2,100 files outside the root. It failed before the fix. API rows in the unit tests now look like those of the service.
- Checked with the installed 0.8.0 service: three drives listed, results in 25 to 300 ms. All tools but tags were checked on invented folders, including Unicode names, UTF-16, a Word file, exclusions, paths outside the root and a stopped service. The user has no tags, so tag results come from unit tests only.
- Claude Code as the client: with the installed server no answer to four of five questions, with the fixed one all five correct.
- Clippy and 888 tests (15 ignored) passed. The packaging test was not run.
- The installed copy is 0.8.0. The update to 0.8.1 has not happened yet.

## 2026-12-31 15:45 Release 0.8.2

- The packages were built from `0ca46e0`. The packaged program passed the packaging test, the corrected smoke test, all 51 MCP checks on invented folders and the five questions with Claude Code.
- The corrected smoke test looks at the results only, not at the repeated query. It fails on the public 0.8.1.
- The publisher signed the MSI in their own window. The signature matches the update key.
- The five draft files equaled the local build. After publishing, downloads without an account passed checksums and signature, and the public ZIP passed the smoke test.
- Not tested: updating an installed copy to 0.8.2, and tag tools with real tags through MCP.

## 2026-12-31 22:33 Installed 0.8.2 tested

- FFinder's own updater replaced the installed 0.8.0 with 0.8.2 at 22:22 (Windows Installer log, one product left). The program file equals the release.
- After the restart, `C:\` was scanned for about seven minutes, partly while other tests ran. Until then, searches there returned nothing through MCP and the command line. `search_files` gave no warning: `stale_warning` looks at the service and volumes, not at folder states. `index_status` and `list_roots` do show the scan.
- After the scan: 19 of 19 `Cargo.toml` files, the right line in `scope.rs`, 24 ZIP entries, and paths outside the root refused. A root written with `/` gives the same rows. Claude Code answered all five questions correctly. During the scan it could answer one.
- All 51 checks on invented folders passed with the same program file and a private service.
- `created_yyyymmdd` returns Unix seconds (19 of 19 rows). `modified_yyyymmdd` is a date.
- `C:\` now has a saved index of 287 MB. Whether the next start is faster was not tested.
- The user has no tags, so tag tools with real tags are still not tested.

## 2027-01-01 00:54 Scan warning and 0.8.3 prepared

- `scan_notice` in `ffinder-ipc` names every folder whose scan runs or waits. `search_files`, `search_content` with a `query` and the command line (`no_results`) use it. The scan state decides, because a partly readable drive stays `stale` for good.
- `created_yyyymmdd` is a local date. The guides wrongly said that `modified:` uses UTC.
- Five tests were written first and failed for the expected reason. One of them runs the MCP server against a real private service. Clippy, 892 tests (15 ignored) and the packaging test passed.
- Packaged program: smoke test, 53 checks on invented folders and the five questions with Claude Code passed. During a first scan of `C:\Windows`, 0.8.2 gave 51 empty replies without a reason and 0.8.3 gave none. Query times are the same as in 0.8.2.
- FFinder is in the user configuration of Claude Code with one `--root` and without content access. The saved entry was tested.
- Not tested: the update from 0.8.2 to 0.8.3, and a running `ffinder mcp` during an update.

## 2027-01-01 08:42 0.8.3 signed

- The user signed the MSI. `minisign` accepts it with `assets/update-key.pub` (trusted comment `FFinder 0.8.3 windows-x64`), and all three checksums match.
- Nothing was pushed or published. Publishing waits for the user.

## 2027-01-01 09:05 0.8.3 published

- `main` and the tag `v0.8.3` point to `9db6fb7`. The draft files were identical to the signed local files before publishing.
- Downloaded without an account: checksums, signature and update key are correct, and the ZIP passes the smoke test. The notes and README pages show 0.8.3.
- The `releases/latest` link, which the updater uses, still showed 0.8.2 for more than 30 seconds after publishing. It now shows 0.8.3.
- GitHub Actions is still off.
- Not tested: the update from 0.8.2 to 0.8.3.

## 2027-01-01 09:10 Installed 0.8.3 tested, license and contribution files

- The installed program is identical to the release. About a minute after its start, `C:\` was ready from the saved index.
- While two other drives were read, MCP and the command line named them. The warning ended with each scan, and the scope on `C:\` had no false warning.
- All 53 checks on invented files and the command line checks passed. Claude Code answered five of five questions.
- `within:crates` returned nothing without a reason, because `within:` needs a full path.
- `LICENSE-APACHE` missed several phrases and the appendix since the first commit. It is now the official text.
- `LICENSE` was removed from the repository and the packages, because GitHub did not recognize the license with it. The packaging test passed.
- The program contains 193 Rust libraries, and the packages have no notices for them. Many of the licenses ask for one, and so do the built-in fonts.

## 2027-01-01 09:55 0.8.4 prepared

- `scripts/write-third-party-licenses.ps1` writes the license texts of 193 libraries and the fonts into every package, and copies the file that Rust ships for its standard library. It stops if a library has no license text and its license asks for one.
- The query parser refuses a relative folder in `in:` and `within:` (`RelativeFolder`). MCP returns an error, and the command line ends with 4 instead of 5.
- Both new tests failed first for the expected reason. Clippy, 894 tests (15 ignored) and the packaging test passed.
- Packaged program: smoke test, 53 checks on invented files, relative folders through MCP, and five questions with Claude Code passed. The MSI holds exactly the staged files.
- Not tested: the new message in the real window, exit code 4 for a relative folder with a real 0.8.4 service, and the update from 0.8.3 to 0.8.4.

## 2027-01-01 11:00 README recordings, ZIP and conversion fix

- The signature and the three checksums of the 0.8.4 files were correct.
- README shows each feature with a looping GIF (`assets/demo-*.gif`, 6.2 MB in total) of the real window with invented files, a private service and a private profile. The command line and AI client previews are drawn from real output. Three old screenshots were removed.
- Found while recording: `open_archives` and `open_conversion` kept the forward slashes of the index, and `checked::item` refuses them. Convert, Create ZIP, inspect, test and extract failed for every file from a search, also in 0.8.3. Both new tests failed first. 896 tests passed (15 ignored), clippy for the window crate and the packaging test passed.
- The recordings with ZIP and PDF output show the fixed code working. The signed 0.8.4 files do not have the fix.

## 2027-01-01 16:05 0.8.4 published

- Rebuilt from `b0f0052`. Against the first 0.8.4 build, only `ffinder.exe`, README and metadata differ. Clippy for the workspace, 896 tests (15 ignored) and the packaging test passed. The packaged program passed the smoke test, 53 checks on invented files and the relative-folder checks through MCP.
- The user signed the new MSI. The draft files were identical to the local files. Downloads without an account passed checksums, signature and the smoke test, and `releases/latest` shows 0.8.4.
- README on GitHub: no broken picture, no broken link inside the page.
- `ffinder.exe` contains folder paths of the build PC with the Windows user name. 0.8.2 and 0.8.3 have them too.
- Not tested: ZIP and conversion by hand in the packaged program, the update from 0.8.3 to 0.8.4, and exit code 4 with a real 0.8.4 service.

## 2027-01-01 16:20 User name removed from future builds

- All 850 places were source paths of Rust libraries below `.cargo`. `package-release.ps1` now maps that folder to `cargo` and refuses a program that contains the home folder of the builder. The new packaging check failed first, then passed.
- A test build as 0.8.5 had no user name in the program, ZIP or MSI, and passed the smoke test and 53 checks on invented files. It was deleted and not published.
- All 19 published releases, 0.4.0 to 0.8.4, contain the name (checked in the local packages).

## 2027-01-01 18:00 0.8.5 published

- Built from `ae75c7e`. Clippy, 896 tests (15 ignored), the packaging test, the smoke test, 53 checks on invented files and the relative-folder checks through MCP passed. The ZIP and the MSI do not contain the user name of the build PC.
- The user signed the MSI. Draft and public files were identical to the local files. Checksums, signature and smoke test of the public files are correct, and `releases/latest` shows 0.8.5.
- Not tested: the update of an installed copy, and ZIP and conversion by hand in the packaged program.

## 2027-01-01 18:30 Update check at every start

- Before, FFinder checked once a day, also counted across restarts. Now each start checks once, and a running FFinder checks once a day. A failed check at the start is repeated up to four times, a minute apart. The consent, the request and its data are the same. ADR 0007, the guide and the security page are updated.
- Two tests failed first for the expected reason. Not tested: a real start with Windows.
- 897 tests passed (15 ignored) and clippy is clean. In the first run, six tests in `autonomous_runtime.rs` failed because their private service could not be reached yet (Windows error 2). That code was not changed, and the group passed twice afterwards. The cause was not found.

## 2027-01-01 21:45 Used the program to check the fixes

- The installed copy is 0.8.5 and equals the release. Read-only checks with the real index passed: command line, exit code 4 for `within:Projects`, no false scan warning, dates, MCP, and five of five questions with Claude Code.
- An isolated copy of the current source (own pipe, own instance name, own profile) was used through its real window on invented files. Results were checked on disk with other programs. Passed: create, inspect, test and extract ZIP files, a damaged ZIP, all four picture conversions tested (JPEG to PNG, PNG to JPEG, PNG to WebP, two pictures to PDF), rename and undo, copy, move, Recycle Bin, tags, contents (also Word), compare, locks, duplicates, similar photos, cleanup, filters, preview, live changes, hide and reopen, and a killed background service.
- Update check at start: passed with a check seconds before, without network (a new try after 60 seconds), turned off, before consent, **Later** and **Skip this version**. It found the real 0.8.5.
- Two flaws fixed: a refused **Create ZIP** still showed the success message of the previous one, and "1 files have copies". 898 tests passed (15 ignored).
- Not tested: a real sign-in to Windows, the tray menu, the installer and the in-app update of this build, the compact launcher, and the two flaws again in the window.

## 2027-01-01 21:55 0.8.6 published

- Built from `6123329`. Clippy, 898 tests (15 ignored), the packaging test, the smoke test and 53 checks on invented files passed. The release files do not contain the user name of the build PC.
- The user signed the MSI. Draft and public files were identical to the local files. Checksums, signature and smoke test of the public files are correct, and `releases/latest` shows 0.8.6.
- Not tested: the update of an installed copy to 0.8.6, and a real sign-in to Windows.

## 2027-01-01 22:10 Installed 0.8.6 tested

- FFinder's own updater installed 0.8.6. The program and its runtime files equal the release. Two seconds after the restart, it checked for a new version, although it had checked earlier the same day.
- With the real index: command line, exit codes 4 and 5, MCP and the saved Claude Code connection work. No false scan warning. Claude Code answered five of five questions.
- With the same program file and a private service, all 53 checks on invented files and the relative-folder checks passed.
- Not tested: a start together with Windows, because the PC was not restarted.

## 2027-01-02 14:33 Audit and release 0.8.7

- No secrets, email addresses or user names were found in the public Git history.
- `zip` 7.3.0 to 9.10.1 and `quick-xml` 0.38.4 to 0.41.0. `cargo audit` reports no vulnerabilities and five unmaintained libraries; `chrono` and `ttf-parser` are in the Windows program. Trivy missed `quick-xml`, so use `cargo audit` before a release.
- The workspace now needs Rust 1.89.
- Removed on GitHub with the user's approval: 38 program files of 0.4.0 to 0.8.4 and 13 Actions packages. Dependabot alerts are on, with none open.
- Verified: 899 tests, Clippy, packaging test, smoke test, 53 feature checks, same program in MSI and ZIP, valid signature, public downloads identical.
- Not tested: an installed 0.8.7 and its window.
