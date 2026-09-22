---
project: FFinder
updated: 2026-07-02
---

# Session Log

## 2026-09-22 - Live baseline capture and path/median fixes

- Recorded a portable-service baseline at `artifacts/v1-baseline/2026-09-22/` for a 4-entry NTFS folder. Startup median 93.56 ms, query median 98.336 ms, memory peak 8.711 MiB, indexing 109.474 ms, reconciliation 99.064 ms with outcome `stale`.
- Fixed drive-letter scan paths that kept the root separator, and fixed baseline median indexing so three samples use the middle value.
- Focused `ffinder-folder-index` tests and `scripts/test-v1-baseline.ps1` passed. The temporary portable service was shut down.
- Performance thresholds and the clean-VM release smoke remain open.

## 2026-07-04 - Phase 10 V1 Hardening Kickoff

- Continued from pushed Phase 09 checkpoint `b7d76ec` and progress checkpoint `10abe87`.
- Source reference: `docs/implementation-phases/10-v1-hardening-and-power-features.md`.
- User explicitly deferred MSI install/upgrade/uninstall workflow polish as a TODO until the broader project is complete.
- First bounded scope: local project-owned user-profile data for optional search/run history, saved filters/bookmarks, and versioned file-list export/import.
- Deferred from this slice: ReFS, shell integration, regex mode, content indexing, enterprise ACL-aware mode, and installer polish.
- RED evidence: focused `ffinder-user-profile --test profile_store` failed on missing user-profile and file-list APIs before implementation.
- Implemented `crates/user-profile` with history privacy controls, most-recent deduplicated history, saved filters, bookmarks, versioned profile text, and versioned file-list export/import.
- Updated Phase 10, user, security, known-limitations, docs index, README, progress, and Obsidian notes.
- Verification passed: focused profile tests, focused profile clippy, `rtk git diff --check`, and full `scripts/verify-rust.ps1`.
- Implementation checkpoint `d0393b1` was pushed to `origin/phase00-01-foundation-usn-scaffold`.
- Continued Phase 10 with explicit local CLI utilities for project-owned profile and file-list files.
- RED evidence: focused `ffinder-cli --test automation_cli` failed with usage exit `2` for missing `profile` and `file-list` commands.
- Implemented `profile show`, `profile record-search`, `profile add-filter`, `profile add-bookmark`, `file-list export`, and `file-list import` over caller-provided local files without IPC requests.
- Updated CLI reference, user guide, security model, known limitations, and V1 power-feature docs.
- Verification passed: focused CLI automation tests, focused profile tests, focused CLI clippy, `rtk git diff --check`, and full `scripts/verify-rust.ps1`.
- Local profile CLI checkpoint `07ad44f` was pushed to `origin/phase00-01-foundation-usn-scaffold`.

## 2026-07-05 - Phase 10 GUI Profile Controls

- Continued from pushed Phase 10 progress checkpoint `66d87cf`.
- Scope: explicit GUI profile-file controls over the project-owned `ffinder-user-profile` format.
- RED evidence: focused `ffinder-gui --test gui_state` failed on missing `set_profile_path`, `load_profile`, `save_current_search_filter`, `save_bookmark`, and profile view getters.
- Implemented GUI state support for loading saved filters/bookmarks, saving current search text as a named filter, and saving named bookmark paths to caller-provided local profile files.
- Added a modest Settings view surface for profile path, load, save current search, save bookmark, saved filters, and bookmarks.
- Verification passed: focused GUI state tests, focused GUI clippy, `rtk git diff --check`, and full `scripts/verify-rust.ps1`.

## 2026-07-05 - Phase 10 Diagnostics Collect

- Continued Phase 10 with a read-only diagnostics CLI slice.
- RED evidence: focused `ffinder-cli --test automation_cli diagnostics_collect_json_combines_status_and_folder_root_state` failed with usage exit `2` before the command existed.
- Implemented `ffinder diagnostics collect` over existing IPC contracts: negotiate once, request `Status`, request `FolderRoots`, and render combined human/JSON/CSV diagnostics.
- Updated CLI reference, user guide, troubleshooting guide, and V1 power-feature docs.
- Verification passed: focused diagnostics test, full CLI automation, focused CLI clippy, `rtk git diff --check`, and full `scripts/verify-rust.ps1`.

## 2026-07-04 - Phase 09 Packaging Release Ops Kickoff

- Continued from pushed Phase 08 checkpoint `7360c22` and progress checkpoint `803c7b4`.
- Source reference: `docs/implementation-phases/09-packaging-release-and-ops.md`.
- First bounded scope: portable ZIP packaging, SHA-256 checksums, release content tests, release workflow scaffolding, release docs/templates, issue templates, and unsigned/MSI preflight metadata.
- Constraint: a real MSI that registers/removes a production service is blocked until the project has a production service executable and installer project. This checkpoint will make that explicit in release metadata and docs.
- RED evidence: `scripts/test-release-packaging.ps1` failed first because `scripts/package-release.ps1` did not exist.
- Implemented portable packaging script, release metadata/checksum generation, CI/release workflows, issue templates, release docs, and alpha checklist.
- Verification passed: `scripts/test-release-packaging.ps1`, `scripts/package-release.ps1 -Version 0.4.0-preview -NoMsi`, `rtk git diff --check`, and full `scripts/verify-rust.ps1`.
- Implementation checkpoint `b7d76ec` was pushed to `origin/phase00-01-foundation-usn-scaffold`.

## 2026-07-04 - Phase 08 Folder Fallback Foundation

- Continued from pushed Phase 07 checkpoint `d9d6c87` and progress checkpoint `64a8a0e`.
- Added source-aware search row identity in `ffinder-query-engine` and `ffinder-ipc`, preserving existing path-bearing result rows while carrying `unknown`, `volume`, or `folder_root` source tags.
- Added `crates/folder-index` with folder root ids/config, include/exclude rule validation, recursive scan output, cancellation checks, offline state, stale scan reports, and entry limits.
- Added IPC `FolderRoots` request/response plus `FolderRootStatus`/`FolderRootFreshness` and `ServiceState::with_folder_roots`.
- Added CLI `ffinder folders` plus source-tagged search JSON/CSV output, and updated GUI state/shell to display folder roots and result source identity.
- Added `docs/20_folder_indexing_fallback.md` and updated CLI, GUI, docs index, and Phase 08 docs.
- TDD evidence: focused tests were added before implementation for query source rows, IPC roundtrips, folder scanner/rules, CLI folder/source output, and GUI folder/source state.
- Verification passed: focused `ffinder-query-engine --test evaluator`, `ffinder-ipc --test protocol`, `ffinder-ipc --test service_core`, `ffinder-folder-index`, `ffinder-cli --test automation_cli`, `ffinder-gui --test gui_state`; `rtk git diff --check`; and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.
- Implementation checkpoint `7360c22` was pushed to `origin/phase00-01-foundation-usn-scaffold`.

## 2026-07-04 - Phase 07 GUI MVP

- Implemented `crates/ffinder-gui` with a testable state/view-model boundary and `egui`/`eframe` shell.
- Added fake-IPC GUI tests for status, service unavailable, rebuild required, stale/dirty freshness, search rows, invalid query, permission denied, cancellation, sorting, and metadata warning.
- Kept the GUI as an unprivileged IPC client using existing Phase 06 contracts and named-pipe adapter.
- Added `docs/19_gui_mvp.md`; updated Phase 07, security, docs index, Progress, Tasks, and Obsidian notes.
- Verification passed: focused GUI tests, GUI clippy, GUI package tests, `rtk git diff --check`, and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.
- Implementation commit `d9d6c87` was pushed to `origin/phase00-01-foundation-usn-scaffold`.

## 2026-06-30

- Initialized `project-progress/` from the local project-progress template requirements.
- Started the implementation phase documentation task approved in the user-provided execution plan.
- Added `docs/implementation-phases/README.md` and Phase 00 through Phase 11 execution reference files.
- Updated `docs/README.md` and `docs/05_implementation_roadmap.md` to link to the detailed phase guide.
- Verified with the required `rg` commands; the placeholder scan found no matches.
- Began initial GitHub backup to `https://github.com/AndriiLavrekha/FFinder`.
- Confirmed `origin` already points to the requested repository and the remote has no heads at kickoff.
- Ran verification before backup:
  - `rustup run stable cargo fmt --all --check`
  - `rustup run stable cargo clippy --workspace --all-targets`
  - PowerShell-set `RUSTC=(rustup which rustc)` with `rustup run stable cargo test --workspace`
- Updated repository metadata and release docs from `<owner>` to `AndriiLavrekha`.
- Created initial commit `3f925cd` and pushed `main` to `origin`.
- Verified remote `refs/heads/main` exists at `3f925cd9ded15f06549d725c9294818184a3317f`.

## 2026-06-30 Phase 00/01 Kickoff

- Read `AGENTS.md` and `project-progress/Progress.md` before changing files.
- Confirmed the worktree was clean on `main`, then created branch `phase00-01-foundation-usn-scaffold`.
- Read Phase 00 and Phase 01 implementation references, the unsafe code policy, workspace manifests, and existing Rust crates.
- Reproduced the local Rust toolchain ambiguity: plain `cargo test --workspace` used Chocolatey GNU Rust and Octave MinGW, failing to link because `libpthread.a` was not found.
- Bounded Phase 01 scope to safe parser/path-model scaffolding with no Windows API calls and no unsafe Rust in this pass.
- Added red tests for the new `ffinder-winfs-usn` API. First focused run failed because `crates/winfs-usn/src/lib.rs` did not exist.
- Implemented safe USN_RECORD_V2 parsing into project-owned fields and parent/name path reconstruction.
- Added an additional failing bounds test proving filename offsets inside the fixed record header were incorrectly accepted, then fixed the parser to reject that range.
- Added `scripts/verify-rust.ps1` after reproducing that plain `cargo test --workspace` resolves Chocolatey GNU Rust plus Octave MinGW and fails to link. The script pins `RUSTC`, `RUSTDOC`, and `CARGO_TARGET_DIR`.
- Recorded Phase 00 checks in `docs/implementation-phases/00-foundation-governance-check-2026-06-30.md`.
- Updated README, contributing, security, and phase docs for the new scaffold and verification path.
- Verification passed with `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`: rustfmt check, clippy with `-D warnings`, and workspace tests all exited 0. Test count observed: core-model 4 unit tests, winfs-usn 4 path tests, winfs-usn 5 parser tests, plus empty binary/lib doctest targets.
- Review agent `Noether` approved the bounded Phase 00/01 changes with no blocking findings.
- Controller reran `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; rustfmt check, clippy with `-D warnings`, workspace tests, and doctests passed.
- Committed the bounded pass as `854d75f` with message `Start Phase 01 USN scaffold`.
- Pushed `phase00-01-foundation-usn-scaffold` to `origin`.

## 2026-06-30 Phase 01 API Boundary Decision

- Read `AGENTS.md`, `project-progress/Progress.md`, and git status before editing; remained on branch `phase00-01-foundation-usn-scaffold`.
- Researched official Microsoft Learn pages for drive discovery, drive type, volume information, `CreateFileW` volume handles, `DeviceIoControl`, USN query/enumeration control codes, MFT enumeration data, journal data, and USN record structures.
- Added `docs/adr/0001-windows-filesystem-api-boundary.md`, accepting a drive-letter NTFS Phase 01 POC and narrow unsafe boundary.
- Added `docs/implementation-phases/01-windows-api-sequence.md`, documenting the ordered sequence from logical drive discovery through parent/name table handoff and error mapping.
- Updated the research map, open questions, decision log, Phase 01 references, project progress, and Obsidian notes.
- Left USN_RECORD_V3 parser scope open for the next implementation decision.
- Verification passed:
  - `rtk rg -n "Windows API sequence|ADR 0001|FSCTL_ENUM_USN_DATA|FSCTL_QUERY_USN_JOURNAL|CreateFileW" docs project-progress`
  - `rtk rg -n "USN_RECORD_V3|MVP parser|unsafe boundary|GetLogicalDriveStringsW|DeviceIoControl" docs project-progress`
  - `rtk git diff --check`
  - `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`
- Controller reran the same blocker-resolution verification commands successfully before committing.

## 2026-06-30 USN_RECORD_V3 Parser Support

- Read `AGENTS.md`, `project-progress/Progress.md`, and git status before editing; remained on branch `phase00-01-foundation-usn-scaffold` with a clean worktree.
- Started a TDD pass to add safe USN_RECORD_V3 parsing without Windows API calls, FFI, or unsafe Rust.
- Confirmed the active source is Microsoft Learn `USN_RECORD_V3`, which documents `FILE_ID_128` file identifiers, runtime filename offset/length handling, 64-bit buffer alignment, and minor-version compatibility expectations.
- Red evidence: `rtk rustup run stable cargo test --target-dir target/stable-msvc -p ffinder-core-model file_key_supports_ntfs_and_refs_shapes` failed with missing `FileKey::FileId128`; `rtk rustup run stable cargo test --target-dir target/stable-msvc -p ffinder-winfs-usn --test usn_record_parser` failed with missing `UsnRecordVersion::V3` and `FileKey::FileId128`.
- Implemented `FileKey::FileId128([u8; 16])`, `UsnRecordVersion::V3`, and safe V3 parser offsets for `FILE_ID_128`, USN, reason, file attributes, and UTF-16 filename.
- Green evidence: focused parser tests passed (`11 passed`), `rtk git diff --check` exited 0, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0 after fmt, clippy, workspace tests, and doctests.
- Created a local commit with message `Add USN_RECORD_V3 parser support`; branch was not pushed.
- Controller reran clean focused checks for `ffinder-core-model` and `ffinder-winfs-usn` after fixing PowerShell escaping, then reran `scripts/verify-rust.ps1`; all exited 0.
- Pushed commit `7b41223` to `origin/phase00-01-foundation-usn-scaffold`.

## 2026-06-30 Drive Discovery and Filesystem Detection Slice

- Read `AGENTS.md`, `project-progress/Progress.md`, RTK guidance, current git status, ADR 0001, and `docs/implementation-phases/01-windows-api-sequence.md` before editing.
- Confirmed the active branch is `phase00-01-foundation-usn-scaffold` and the worktree had no status entries before edits.
- Started a TDD pass for safe drive-letter discovery and filesystem detection using only `GetLogicalDriveStringsW`, `GetDriveTypeW`, and `GetVolumeInformationW`.
- Scope guard: no `CreateFileW`, no `DeviceIoControl`, and no `FSCTL_*` USN journal query/enumeration in this slice.
- Red evidence: `rtk rustup run stable cargo test --target-dir target/discovery-red -p ffinder-winfs-usn --test drive_discovery` failed with unresolved imports for `DriveRoot`, `DriveType`, `FilesystemMetadata`, `NtfsCandidate`, error types, and `discover_drive_roots`.
- Implemented `crates/winfs-usn/src/volume.rs` with safe owned public types and Windows-only FFI calls for `GetLogicalDriveStringsW`, `GetDriveTypeW`, `GetVolumeInformationW`, plus `GetLastError` mapping.
- Added pure tests for drive-root normalization, drive-type mapping, NTFS candidate filtering, and Win32 error mapping. Added an ignored Windows smoke test for drive-root discovery.
- Green evidence: focused `ffinder-winfs-usn` tests passed; the ignored Windows smoke test passed when explicitly run; `rtk git diff --check` exited 0; `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Boundary scan: `rtk rg -n "CreateFileW|DeviceIoControl|FSCTL_QUERY_USN_JOURNAL|FSCTL_ENUM_USN_DATA|FSCTL_" crates\winfs-usn` returned no matches.
- Controller reran `drive_discovery` focused tests: 7 passed and 1 ignored.
- Controller reran `rtk rg -n "CreateFileW|DeviceIoControl|FSCTL_" crates/winfs-usn`; it returned no matches.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `5f877c4` to `origin/phase00-01-foundation-usn-scaffold`.

## 2026-07-01 Read-Only Journal Query Boundary

- Added read-only volume handle path conversion, `CreateFileW` opening, RAII `CloseHandle`, and `DeviceIoControl(FSCTL_QUERY_USN_JOURNAL)` metadata query.
- Kept raw handles and buffers inside `crates/winfs-usn`; no enumeration control code was added.
- TDD red evidence from the worker: focused `journal_query` test initially failed on unresolved imports/methods/variants for the missing API.
- Controller verification:
  - focused `journal_query` tests passed: 3 passed and 1 ignored manual smoke.
  - `rtk rg -n "FSCTL_ENUM_USN_DATA" crates/winfs-usn` returned no matches.
  - `rtk git diff --check` exited 0.
  - `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Pushed commit `4734168` to `origin/phase00-01-foundation-usn-scaffold`.

## 2026-06-30 Read-Only Volume Handle and Journal Query Slice

- Read `AGENTS.md`, `project-progress/Progress.md`, RTK guidance, ADR 0001, and `docs/implementation-phases/01-windows-api-sequence.md` before editing.
- Confirmed the active branch is `phase00-01-foundation-usn-scaffold` and the worktree was clean before edits.
- Started a TDD pass for safe `DriveRoot` to `\\.\X:` conversion, read-only `CreateFileW` volume-handle opening, RAII close, and `FSCTL_QUERY_USN_JOURNAL` metadata querying.
- Scope guard: do not implement `FSCTL_ENUM_USN_DATA` or USN record enumeration in this slice.
- Red evidence: `rtk rustup run stable cargo test --target-dir target/journal-red -p ffinder-winfs-usn --test journal_query` failed with unresolved imports/methods/variants for `UsnJournalMetadata`, `open_volume_handle`, `query_usn_journal`, `volume_handle_path`, and journal error variants.
- Implemented an opaque `VolumeHandle`, `VolumeHandlePath`, `UsnJournalMetadata`, read-only `CreateFileW`, RAII `CloseHandle`, and `DeviceIoControl(FSCTL_QUERY_USN_JOURNAL)` conversion to owned metadata.
- Added pure tests for handle path conversion, journal metadata ownership/snapshot boundary, and Win32 error mapping. Added an ignored/manual Windows smoke test for querying the first NTFS candidate.
- Green evidence: focused `ffinder-winfs-usn` tests passed with 25 passed and 2 ignored after using the MSVC-pinned environment.
- Verification passed: `rtk rg -n "FSCTL_ENUM_USN_DATA" crates/winfs-usn` returned no matches, `rtk git diff --check` exited 0, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.

## 2026-07-01 FSCTL_ENUM_USN_DATA Enumeration Boundary

- Read `AGENTS.md`, `project-progress/Progress.md`, RTK guidance, and current git status before editing; remained on branch `phase00-01-foundation-usn-scaffold`.
- Consulted official Microsoft Learn docs for `FSCTL_ENUM_USN_DATA`, `MFT_ENUM_DATA_V0`, `DeviceIoControl`, walking change journal buffers, and `USN_RECORD_V2`/`USN_RECORD_V3`.
- Scope: add a bounded one-batch `FSCTL_ENUM_USN_DATA` boundary plus pure synthetic response walker tests. Do not add a CLI command, repeated streaming loop, or parent/name reconstruction integration in this slice.
- Red evidence: focused `usn_enumeration` tests first failed with unresolved imports for `UsnEnumerationError`, `UsnEnumerationOptions`, `parse_usn_enumeration_response`, and `enumerate_usn_data_batch`. A second red cycle for mapping failed on missing `UsnEnumerationOptions::validate` and `UsnEnumerationError::from_win32`.
- Implemented owned `UsnEnumerationOptions`, `UsnEnumerationBatch`, `UsnEnumerationError`, pure `parse_usn_enumeration_response`, and Windows-only `enumerate_usn_data_batch` using `MFT_ENUM_DATA_V0` and `DeviceIoControl(FSCTL_ENUM_USN_DATA)`.
- Added pure tests for initial snapshot options, continuation plus V2/V3 records, truncated continuation response, malformed record offset/source propagation, `ERROR_MORE_DATA` continuation behavior, buffer-too-small validation, and unexpected Win32 mapping. Added an ignored/manual Windows smoke test for the first NTFS candidate.
- Green evidence: focused `usn_enumeration` tests passed with 7 passed and 1 ignored; crate-level `ffinder-winfs-usn` tests passed with 32 passed and 3 ignored.
- Final verification: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0 after fmt check, clippy with `-D warnings`, workspace tests, and doctests.
- Controller reran focused `usn_enumeration` tests: 7 passed and 1 ignored.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `c38478e` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: CLI/path reconstruction integration over the bounded enumeration API, without widening the Windows boundary.

## 2026-07-01 CLI Path Reconstruction Integration Slice

- Started on branch `phase00-01-foundation-usn-scaffold` with a clean worktree before edits.
- Scope: add a scriptable `ffinder scan <drive-root>` Phase 01 POC path over the existing safe bounded enumeration API.
- Constraints: TDD first; pure CLI tests for parsing, formatting, path-table handoff, and error handling; no daemon, persistence, GUI, production indexing claims, or widened unsafe boundary.
- Red evidence:
  - `rtk rustup run stable cargo test --target-dir target/cli-red -p ffinder-cli --test scan_cli` hit the known GNU linker issue, not a valid red test.
  - Rerun with the MSVC-pinned environment failed as expected: `rtk powershell -NoProfile -ExecutionPolicy Bypass -Command "... cargo test -p ffinder-cli --test scan_cli"` reported `error[E0432]: unresolved import ffinder_cli`.
- Implemented `crates/ffinder-cli/src/lib.rs` and wired `src/main.rs` to a testable outcome API.
- The real scan path validates a drive root, queries filesystem metadata, opens the existing read-only volume handle, queries the USN journal, runs one bounded enumeration batch, and reports path reconstruction counts from `PathTable`.
- Green/focused evidence:
  - `rtk powershell -NoProfile -ExecutionPolicy Bypass -Command "... cargo test -p ffinder-cli --test scan_cli"` passed: 4 passed.
  - `rtk powershell -NoProfile -ExecutionPolicy Bypass -Command "... cargo test -p ffinder-winfs-usn --test path_reconstruction"` passed: 4 passed.
  - `rtk powershell -NoProfile -ExecutionPolicy Bypass -Command "... cargo test -p ffinder-winfs-usn --test usn_enumeration"` passed: 7 passed, 1 ignored.
- Final verification passed before commit: `rtk git diff --check` exited 0; `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Controller reran focused tests after commit `7b7d460`: CLI `scan_cli` passed with 4 passed; `path_reconstruction` passed with 4 passed; `usn_enumeration` passed with 7 passed and 1 ignored.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `7b7d460` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: safely bounded repeated enumeration loop and richer manual Windows smoke reporting, if needed.

## 2026-07-01 Bounded Repeated Enumeration Loop Slice

- Started on branch `phase00-01-foundation-usn-scaffold` with a clean worktree before edits.
- Scope: add a pure/owned bounded repeated enumeration helper over the existing one-batch API and update the CLI scan report to distinguish one-batch versus bounded multi-batch behavior.
- Constraints: TDD first; normal tests must remain pure and not require elevation or live NTFS; keep raw handles, pointers, and OS buffers inside `crates/winfs-usn`; do not add daemon, service, persistence, live replay, GUI, or production indexing claims.
- Red evidence: focused `usn_enumeration` first failed with unresolved imports for `UsnEnumerationLimits`, `collect_usn_enumeration_batches`, and `InvalidLimit`; focused `scan_cli` then failed because `InvalidLimit` was not yet handled by the CLI.
- Implemented `UsnEnumerationLimits`, `BoundedUsnEnumeration`, and pure `collect_usn_enumeration_batches`, then wired `ffinder scan <drive-root>` to use a conservative 4-batch Phase 01 limit.
- CLI reporting now includes `mode`, `max_batches`, `batches_processed`, `records`, continuation, `has_more_data`, `limit_reached`, path handoff counts, and a clear non-production limitation notice.
- Focused green evidence: `scan_cli` passed with 5 passed; `usn_enumeration` passed with 10 passed and 1 ignored; `path_reconstruction` passed with 4 passed.
- Final verification passed: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Controller reran focused tests after commit `aa9104b`: `ffinder-core-model` passed with 9 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `aa9104b` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: Phase 02 name/volume table and parent graph/path model integration before disk I/O.
- Controller reran focused tests after commit `d775558`: CLI `scan_cli` passed with 5 passed; `usn_enumeration` passed with 10 passed and 1 ignored; `path_reconstruction` passed with 4 passed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `d775558` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: elevated/manual Windows smoke scan for the bounded multi-batch report if needed.

## 2026-07-01 Live Smoke Blocker

- Tried `ffinder scan C:` through the MSVC-pinned cargo path after the bounded loop push.
- The CLI reached the live scan path and returned `status=error` with `open volume handle failed: access denied (Win32 5); administrator/elevation may be required`.
- Confirmed this shell is not elevated: `whoami /groups` reports `BUILTIN\Administrators` as deny-only, and the PowerShell administrator role check returned `False`.
- Blocked next action: rerun the bounded scan from an elevated Windows shell and record the live NTFS result.

## 2026-07-01 Root Anchor Fix After Elevated Smoke

- User-provided elevated smoke reached live NTFS enumeration: `records=603`, `batches_processed=1`, `has_more_data=false`, but `paths_resolved=0` and `paths_unresolved=603`.
- Added TDD regression for records whose root parent is `FileKey::Ntfs64(0x0001_0000_0000_0005)` rather than bare `5`.
- Fixed CLI path handoff to infer the full NTFS root anchor from `Ntfs64` record or parent keys whose low 48-bit MFT entry index is `5`, preserving the bare-`5` fallback and ignoring 128-bit key variants.
- Controller verification passed after commit `38901ed`: `scan_cli` passed with 6 passed, `path_reconstruction` passed with 4 passed, `rtk git diff --check` exited 0, and `scripts/verify-rust.ps1` exited 0.
- Pushed commit `38901ed` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: rerun elevated `ffinder scan C:` and confirm `paths_resolved` is above zero.

## 2026-07-01 Elevated Re-Smoke After Root Anchor Fix

- User reran the MSVC-pinned elevated command: `rustup run stable cargo run --target-dir target/stable-msvc -p ffinder-cli -- scan C:\`.
- Live NTFS scan succeeded with `status=ok`, `records=603`, `batches_processed=1`, `has_more_data=false`, and `limit_reached=false`.
- Path handoff improved after `38901ed`: `paths_resolved=4`, `paths_unresolved=599`, satisfying the representative path-resolution smoke check.
- Remaining Phase 01 acceptance gap: scan output reports total `records` but not separate file and directory counts.

## 2026-07-01 CLI File/Directory Count Slice

- Started on branch `phase00-01-foundation-usn-scaffold` with a clean worktree.
- Scope: add explicit scriptable `directories=` and `files=` counts to `ffinder scan <drive-root>` output using `USN_RECORD.file_attributes`.
- Constraints: TDD first, pure focused CLI tests, preserve existing output keys, do not print full real user paths by default, and do not add daemon/service/persistence/live replay/GUI work.
- Red evidence: focused `scan_cli` passed 6 existing tests and failed the new `reports_file_and_directory_counts_from_record_attributes` assertion because `directories=1` was absent.
- Implemented CLI-local counting from `file_attributes & 0x10`, with all non-directory records counted as files for the Phase 01 POC.
- Focused green evidence: `scan_cli` passed with 7 tests; `path_reconstruction` passed with 4 tests.
- Final verification passed: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Controller reran focused tests after commit `ffcc0db`: `scan_cli` passed with 7 tests and `path_reconstruction` passed with 4 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `ffcc0db` to `origin/phase00-01-foundation-usn-scaffold`.
- Phase 01 CLI proof-of-concept acceptance criteria are covered by tests and live smoke evidence; next phase is Phase 02 core model and persistence.

## 2026-07-01 Sequenced NTFS Root Anchor Fix

- Started a focused TDD bug fix on branch `phase00-01-foundation-usn-scaffold` after live elevated smoke reported `records=603`, `paths_resolved=0`, and `paths_unresolved=603`.
- Suspected root cause: CLI path handoff anchors `PathTable` at bare `FileKey::Ntfs64(5)`, while live NTFS records can reference the root as a full 64-bit file reference such as `0x0001_0000_0000_0005`.
- Scope remains narrow: fix CLI root-anchor inference/reporting only, preserve scriptable key/value output, do not print full real user paths, and do not widen into daemon/service/persistence/live replay/GUI work.
- Red evidence: after adding `resolves_paths_when_ntfs_root_reference_includes_sequence_number`, the focused CLI test failed because `paths_resolved=2` was absent.
- Implemented CLI-local NTFS root inference: prefer a `FileKey::Ntfs64` record key with low 48-bit MFT entry index `5`, fall back to a parent key with that index, otherwise keep bare `FileKey::Ntfs64(5)`. `FileId128` is not interpreted with NTFS64 rules.
- Green evidence: the focused regression passed; full `scan_cli` passed with 6 tests; `path_reconstruction` passed with 4 tests.
- Final verification: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.

## 2026-07-01 Phase 02 Core-Model Value Types Kickoff

- Started the first conservative Phase 02 slice on branch `phase00-01-foundation-usn-scaffold`.
- Scope: add project-owned model value types in `crates/core-model` for item metadata, item kind/lifecycle, dirty-volume state, journal checkpoint identity, and snapshot manifest identity.
- Deferred: no disk serialization, filesystem I/O, WAL/checkpoint files, segment formats, manifest publishing, daemon/service/live replay/GUI work, or Windows API coupling in this crate.
- TDD plan: write focused public API tests first, watch them fail for missing types/accessors, then implement minimal owned Rust types to pass.
- Red evidence: focused `ffinder-core-model` failed with missing public types and constructors/accessors for the new model API.
- Implemented `ItemKind`, `ItemLifecycle`, `ItemMetadataInput`, `ItemMetadata`, `JournalCheckpoint`, `DirtyVolumeReason`, `DirtyVolumeState`, `SnapshotSchemaVersion`, `SnapshotGeneration`, and `SnapshotManifest` in `crates/core-model/src/lib.rs`.
- Green evidence: focused `ffinder-core-model` passed with 9 tests under the pinned Rust environment.
- Final verification before closeout: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.

## 2026-07-01 Phase 02 Name Volume Graph Kickoff

- Started the next conservative Phase 02 in-memory model slice on `phase00-01-foundation-usn-scaffold`.
- Scope: add project-owned `core-model` name/volume tables plus parent graph/path reconstruction over `ItemMetadata`.
- Deferred: no disk serialization, WAL/checkpoint files, filesystem I/O, daemon/service, live replay, GUI, or production privilege behavior.
- TDD plan: add focused failing `ffinder-core-model` tests first for table interning, path reconstruction, cycle reporting, and missing-parent/name reporting; then implement the minimal API.
- Red evidence: focused `ffinder-core-model` failed with missing `NameTable`, `NameId`, `VolumeTable`, `VolumeRecord`, `FileIdentity`, `ParentGraph`, `PathModelError`, `NameTableError`, and `VolumeTableError`.
- Implemented deterministic in-memory name and volume interning, volume-scoped file identity, and a simple `ParentGraph` that reconstructs paths from `ItemMetadata` by `ItemId` or file identity.
- Error handling is explicit for missing names, missing volumes, missing items/identities, missing parents, and cycles; reconstruction remains uncached and bounded to a single parent walk.
- Green evidence: focused `ffinder-core-model` passed with 15 tests under the pinned MSVC target.
- Pre-final workspace verification passed: `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Controller reran focused tests after commit `9e4b394`: `ffinder-core-model` passed with 15 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `9e4b394` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 persistence modeling with snapshot layout/segment/checkpoint invariants; disk I/O remains deferred.

## 2026-07-01 Phase 02 Snapshot Segment Recovery Model

- Started the next conservative Phase 02 persistence-model slice on `phase00-01-foundation-usn-scaffold` with a clean worktree.
- Scope: model snapshot layout identity, item/name/volume/metadata segment descriptors, manifest segment entries, manifest validation, checkpoint durability, and current/last-known-good recovery decisions in memory.
- Deferred: no serde dependency, disk serialization, filesystem I/O, manifest pointer, WAL/checkpoint files, daemon/service/live replay/GUI, or Windows API coupling.
- Red evidence: focused `ffinder-core-model` failed with missing `SnapshotLayoutIdentity`, `SnapshotSegmentKind`, `SnapshotSegmentDescriptor`, `SnapshotManifestSegment`, `SnapshotManifestError`, `CorruptManifestReason`, `CheckpointDurability`, and recovery decision APIs.
- Implemented dependency-free project-owned value types and pure validation/recovery logic in `crates/core-model/src/lib.rs`.
- Green evidence: focused `ffinder-core-model` passed with 21 tests under the MSVC-pinned environment.
- Final verification passed: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Controller reran focused tests after commit `4eedcc7`: `ffinder-core-model` passed with 21 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `4eedcc7` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with persistence commit protocol modeling before serialization or disk I/O.

## 2026-07-01 Phase 02 Persistence Commit Protocol Model

- Continued Phase 02 on `phase00-01-foundation-usn-scaffold` with a pure `crates/core-model` persistence commit protocol model.
- Scope: in-memory staged, pending, current, and last-known-good generation pointers; staged-manifest durability transitions; pending-to-current promotion; checkpoint write eligibility after durable manifest generation; and recovery decisions for pending completion, current/LKG fallback, and rebuild.
- Deferred: no serde dependency, disk serialization, filesystem I/O, manifest pointer files, WAL/checkpoint files, daemon/service, live replay, GUI, or Windows API coupling.
- Red evidence: focused `ffinder-core-model` failed with missing `SnapshotCommitState`, `ManifestPointerSet`, checkpoint write decision, and commit recovery APIs.
- Green evidence: focused `ffinder-core-model` passed with 24 tests under the MSVC-pinned environment.
- Final verification passed: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Controller reran focused tests after commit `534c80f`: `ffinder-core-model` passed with 24 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `534c80f` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 only with an explicitly scoped pure persistence boundary; disk I/O remains deferred.

## 2026-07-02 Phase 02 Serialization Format Model Kickoff

- Continued Phase 02 on `phase00-01-foundation-usn-scaffold` after pushed checkpoint `534c80f`.
- Scope: dependency-free, pure `core-model` value types and validation helpers for snapshot/segment serialization format boundaries before disk I/O.
- Deferred: no serde dependency, actual file serialization, filesystem calls, manifest pointer files, WAL/checkpoint files, daemon/service, live replay, GUI, or Windows API coupling.
- TDD plan: add focused failing `ffinder-core-model` tests first for format identity, payload envelope validation, deterministic manifest ordering, and compatibility decisions.
- Red evidence: focused `ffinder-core-model` failed with missing `SnapshotSegmentPayloadEnvelope`, `SnapshotSegmentMagic`, `SegmentPayloadChecksum`, deterministic ordering, and compatibility APIs.
- Implemented snapshot schema/segment format compatibility decisions, deterministic manifest segment ordering, segment payload magic bytes, byte lengths, dependency-free FNV-1a checksums, and borrowed-slice envelope validation in `crates/core-model/src/lib.rs`.
- Green evidence: focused `ffinder-core-model` passed with 28 tests under the MSVC-pinned environment.
- Final verification passed: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Controller reran focused tests after commit `1836066`: `ffinder-core-model` passed with 28 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `1836066` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 only with another explicitly scoped persistence boundary, such as dependency-free segment byte encoding/decoding over in-memory buffers; disk I/O remains deferred.

## 2026-07-02 Phase 02 Segment Byte Codec

- Continued Phase 02 on `phase00-01-foundation-usn-scaffold` after pushed checkpoint `1836066`.
- Scope: dependency-free segment payload byte encoding/decoding over `Vec<u8>` and `&[u8]` only in `crates/core-model`.
- Deferred: no serde dependency, `std::fs`, file/open/rename behavior, manifest pointer files, WAL/checkpoint files, daemon/service, live replay, GUI, or Windows API coupling.
- Red evidence: focused `ffinder-core-model` failed with missing segment byte header length, owned encoder, borrowed decoder, borrowed segment view, and decode error APIs.
- Implemented a fixed little-endian segment header carrying magic, kind, format version, generation, payload length, and checksum; decode validates short headers, unknown kind codes, zero format versions, length mismatches, and checksum mismatches.
- Green evidence: `rtk powershell -NoProfile -Command '$env:RUSTC = (& rustup which rustc).Trim(); $env:RUSTDOC = (& rustup which rustdoc).Trim(); $env:CARGO_TARGET_DIR = (Join-Path target stable-msvc); rustup run stable cargo test -p ffinder-core-model segment_byte --lib'` exited 0 with 2 tests.
- Final verification passed: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Controller reran focused tests after commit `d7ea686`: `ffinder-core-model` passed with 30 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `d7ea686` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 only with another explicitly scoped persistence boundary, such as WAL/update-log modeling or row-level segment content serialization over in-memory buffers; disk I/O remains deferred.

## 2026-07-02 Phase 02 WAL Update Log Model

- Continued Phase 02 on `phase00-01-foundation-usn-scaffold` after pushed checkpoint `4136659`.
- Scope: pure in-memory WAL/update-log contract modeling in `crates/core-model` only.
- Planned tests: focused failing `ffinder-core-model` tests for entry identity/kinds, strictly increasing sequence validation, checkpoint boundary generation gating, and replay planning from a snapshot generation plus ordered entries.
- Deferred: no serde dependency, `std::fs`, file/open/rename behavior, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, or Windows API coupling.
- Red evidence: focused `ffinder-core-model` failed with missing `UpdateSequenceNumber`, `UpdateLogEntry`, update-log entry kind/class, validation, checkpoint boundary, and replay planning APIs.
- Implemented dependency-free update sequence numbers, upsert/tombstone/rename/checkpoint boundary entries, strict positive/increasing sequence validation, checkpoint boundary generation validation against a durable snapshot generation, and replay planning over ordered entries.
- Green evidence: focused `ffinder-core-model` update-log tests passed with 4 tests under the MSVC-pinned environment.
- Final verification passed: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Controller reran focused tests after commit `d54f64a`: `ffinder-core-model` passed with 34 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `d54f64a` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 only with another explicitly scoped pure persistence boundary, such as row-level segment content serialization over in-memory buffers; disk I/O remains deferred.

## 2026-07-02 Phase 02 Row Segment Serialization Kickoff

- Continued Phase 02 on `phase00-01-foundation-usn-scaffold` at checkpoint `b21d3a8`.
- Scope: dependency-free row-level name-table segment content serialization over `Vec<u8>` and `&[u8]` only, suitable for wrapping in the existing segment byte codec.
- Deferred: no serde dependency, filesystem I/O, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, or Windows API coupling.
- Planned TDD: add focused failing `ffinder-core-model` tests first for deterministic row ordering, roundtrip decode, and malformed row errors.
- Red evidence: focused `ffinder-core-model` failed with missing `encode_name_table_segment_rows`, `decode_name_table_segment_rows`, and `NameTableSegmentDecodeError`.
- Implemented a deterministic binary name-row payload: `u32` row count, then ordered `u32` name id, `u32` UTF-8 byte length, and raw UTF-8 bytes.
- Green evidence: focused `ffinder-core-model` name-table segment tests passed with 2 tests.
- Final verification passed: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Controller reran focused tests after commit `3df2db2`: `ffinder-core-model` passed with 36 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `3df2db2` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary, such as volume-row or metadata-row segment content serialization; disk I/O remains deferred.

## 2026-07-02 Phase 02 Volume Row Serialization Kickoff

- Continued Phase 02 on `phase00-01-foundation-usn-scaffold` after pushed checkpoint `f840815`.
- Scope: dependency-free row-level volume-table segment content serialization over `Vec<u8>` and `&[u8]` only, suitable for wrapping in the existing segment byte codec.
- Planned TDD: focused failing `ffinder-core-model` tests first for deterministic row ordering, all current `FileKey` variants, and malformed row errors including short headers, non-sequential ids, invalid UTF-8, unknown file-key tags, truncation, duplicates, and trailing bytes.
- Deferred: no serde dependency, filesystem I/O, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, or Windows API coupling.
- Red evidence: focused `ffinder-core-model` failed with missing `encode_volume_table_segment_rows`, `decode_volume_table_segment_rows`, and `VolumeTableSegmentDecodeError`.
- Implemented deterministic volume-row payloads: `u32` row count, ordered `u32` volume id, `u32` volume key byte length, `u32` root prefix byte length, `u8` file-key tag, UTF-8 volume key bytes, UTF-8 root prefix bytes, and fixed root file-key bytes.
- Green evidence: focused `ffinder-core-model` volume-table segment tests passed with 2 tests; full `ffinder-core-model --lib` passed with 38 tests.
- Final verification passed: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Controller reran focused tests after commit `414dd3f`: `ffinder-core-model` passed with 38 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `414dd3f` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary, such as metadata-row or item-row segment content serialization; disk I/O remains deferred.

## 2026-07-02 Phase 02 Metadata Row Serialization Kickoff

- Continued Phase 02 on `phase00-01-foundation-usn-scaffold` after pushed checkpoint `57a6769`.
- Scope: dependency-free metadata-row segment content serialization over `Vec<u8>` and `&[u8]` only in `crates/core-model`, suitable for wrapping in the existing segment byte codec.
- Planned TDD: focused failing `ffinder-core-model` tests first for deterministic item-id ordering, current `ItemMetadata` fields, file-key/parent tags, enum tags, malformed buffers, and trailing bytes.
- Deferred: no serde dependency, filesystem I/O, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, or Windows API coupling.
- Red evidence: focused `ffinder-core-model` failed with missing `encode_metadata_segment_rows`, `decode_metadata_segment_rows`, metadata row constants, and `MetadataSegmentDecodeError`.
- Implemented deterministic dense metadata rows: `u32` row count, fixed row header for item id, volume id, name length, file-key tag, parent presence/tag, kind, lifecycle, size, and attributes, followed by tagged fixed-size file keys and UTF-8 name bytes.
- Decode returns owned `ItemMetadata` rows and rejects short headers, non-sequential item ids, invalid kind/lifecycle tags, unknown file-key tags, invalid parent presence/tag combinations, truncated file keys/parent keys/names, invalid UTF-8 names, and trailing bytes.
- Verification note: first full `scripts/verify-rust.ps1` run failed on clippy `too_many_arguments` in a test helper; fixed by changing the test helper to accept `ItemMetadataInput`.
- Final verification passed: focused metadata-row tests passed, full `ffinder-core-model --lib` passed with 40 tests, `rtk git diff --check` exited 0, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Controller reran focused tests after commit `1afb720`: `ffinder-core-model` passed with 40 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed commit `1afb720` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary, such as item-row segment content serialization or additional pure recovery planning; disk I/O remains deferred.

## 2026-07-02 Phase 02 In-Memory Snapshot Segment Set Kickoff

- Continuing Phase 02 after pushed checkpoint `d90d8bf` on `phase00-01-foundation-usn-scaffold`.
- Scope: pure in-memory snapshot segment set assembly and borrowed validation in `crates/core-model` only.
- Planned TDD: focused failing `ffinder-core-model` tests first for complete segment set assembly, required segment presence, duplicate rejection, generation/format mismatches, explicit empty items placeholder validation, and row-payload decode errors.
- Deferred: no serde dependency, filesystem I/O, `std::fs`, file/open/rename behavior, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, or Windows API coupling.
- Red evidence: focused `ffinder-core-model` failed with missing `encode_snapshot_segment_set`, `decode_snapshot_segment_set`, and `SnapshotSegmentSetDecodeError`.
- Implemented dependency-free in-memory `SnapshotSegmentSet`, owned segment bytes, borrowed decode result, assembly over existing name/volume/metadata row encoders, explicit empty items placeholder, and validation for required/duplicate segments plus generation/format mismatches.
- Green evidence: focused `snapshot_segment_set` tests passed with 3 tests; full `ffinder-core-model --lib` passed with 43 tests.
- Final verification passed: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Next: future Phase 02 persistence work remains pre-filesystem until explicitly requested.

## 2026-07-02 Phase 02 Snapshot Segment Set Controller Checkpoint

- Controller reran focused tests after commit `83da3c5`: `ffinder-core-model` passed with 43 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `83da3c5` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary; disk I/O remains deferred.

## 2026-07-02 Phase 02 Item Row Serialization

- Continued Phase 02 after local checkpoint `90257ad` on `phase00-01-foundation-usn-scaffold`.
- Scope: dependency-free item-row segment content serialization over `Vec<u8>` and `&[u8]` only in `crates/core-model`, plus snapshot segment set Items payload wiring.
- Planned TDD: focused failing `ffinder-core-model` tests first for deterministic dense `ItemId` rows containing only `FileIdentity`, malformed decode errors, duplicate identity validation, and segment-set decode exposure.
- Deferred: no serde dependency, filesystem I/O, `std::fs`, file/open/rename behavior, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, or Windows API coupling.
- Red evidence: focused `ffinder-core-model item_segment` failed with missing `ItemRecord`, item row encode/decode APIs, item row error types, and snapshot segment set item-row wiring.
- Implemented `ItemRecord`, deterministic item-row payloads, current `FileKey` variant support, dense id validation, duplicate `FileIdentity` validation, decoded `item_rows()`, and real Items payload assembly/decoding.
- Verification note: first full `scripts/verify-rust.ps1` run failed on clippy `clone_on_copy` in an item-row test assertion; fixed by copying `ItemRecord` values directly.
- Final verification passed: focused item-row tests passed with 3 tests, full `ffinder-core-model` passed with 46 unit tests and 0 doctests, `rtk git diff --check` exited 0, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Next: continue Phase 02 only with another explicit persistence boundary; disk I/O remains deferred.

## 2026-07-02 Phase 02 Item Row Serialization Controller Checkpoint

- Controller reran focused tests after commit `c28371c`: `ffinder-core-model item_segment` passed with 3 tests and 43 filtered.
- Controller reran full `ffinder-core-model`: 46 unit tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `c28371c` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary; disk I/O remains deferred.

## 2026-07-02 Phase 02 Manifest-to-Segment Validation

- Continued Phase 02 after pushed checkpoint `88fdf19` on `phase00-01-foundation-usn-scaffold`.
- Scope: dependency-free manifest-to-segment consistency validation over borrowed in-memory segment bytes in `crates/core-model` only.
- Planned TDD: focused failing `ffinder-core-model` tests first for manifest validation wrapping, borrowed byte decode propagation, missing/duplicate segment bytes, and descriptor mismatches.
- Deferred: no serde dependency, filesystem I/O, `std::fs`, file/open/rename behavior, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, or Windows API coupling.
- Red evidence: focused `ffinder-core-model manifest_segment_validation` failed with missing `validate_snapshot_manifest_segments` and `SnapshotManifestSegmentValidationError`.
- Implemented `validate_snapshot_manifest_segments`, `SnapshotManifestSegmentValidationError`, kind-based matching against manifest descriptors, full descriptor mismatch reporting, and structured missing/duplicate/unexpected byte-kind errors.
- Final verification passed: focused manifest-segment tests passed with 4 tests, full `ffinder-core-model` passed with 50 unit tests and 0 doctests, `rtk git diff --check` exited 0, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Next: continue Phase 02 only with another explicit persistence boundary; disk I/O remains deferred.

## 2026-07-02 Phase 02 Manifest Segment Validation Controller Checkpoint

- Controller reran focused tests after commit `d268917`: `ffinder-core-model manifest_segment_validation` passed with 4 tests and 46 filtered.
- Controller reran full `ffinder-core-model`: 50 unit tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `d268917` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary; disk I/O remains deferred.

## 2026-07-02 Phase 02 Index-Store Generation Publish

- Continued Phase 02 after pushed checkpoint `d268917` on `phase00-01-foundation-usn-scaffold`.
- Scope: first filesystem-backed persistence boundary in new `crates/index-store`; publish one validated snapshot generation directory only.
- Planned TDD: focused failing `ffinder-index-store` tests first for exact segment byte writes, unsafe logical names, manifest/segment validation failure propagation, and existing final generation rejection.
- Deferred: manifest pointer files, WAL/checkpoint files, recovery loading, daemon/service, live replay, GUI, Windows API coupling, serde, and third-party crates.
- RED evidence: focused `ffinder-index-store` failed with missing `SnapshotStore` and `SnapshotStoreError` after correcting test-helper API usage.
- Implemented `SnapshotStore`, `PublishedSnapshotGeneration`, structured publish errors, conservative logical-name validation, same-parent staging under `snapshots`, exact byte writes by `SnapshotSegmentKind`, and final `generation-<n>` directory rename.
- Verification note: first full `scripts/verify-rust.ps1` run failed on rustfmt formatting in the new crate; fixed with `cargo fmt --all`.
- Final verification passed: focused `ffinder-index-store` passed with 4 tests and 0 doctests, `rtk git diff --check` exited 0, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Next: continue Phase 02 with another explicit persistence boundary such as manifest pointer files, recovery loading, or disk-backed WAL/checkpoint files.

## 2026-07-02 Phase 02 Index-Store Publish Controller Checkpoint

- Controller reran focused tests after commit `766a8e0`: `ffinder-index-store` passed with 4 tests and 0 doctests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `766a8e0` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary such as manifest pointer files, recovery loading, or disk-backed WAL/checkpoint files.

## 2026-07-02 Phase 02 Index-Store Current Pointer Kickoff

- Continuing Phase 02 after pushed checkpoint `cc199aa` on `phase00-01-foundation-usn-scaffold`.
- Scope: add a narrow filesystem-backed current-generation pointer API to `crates/index-store`.
- Planned TDD: focused failing `ffinder-index-store pointer` tests first for publish/read, unpublished generation rejection, pointer replacement, strict malformed-content parse errors, and temp cleanup on publish failure where practical.
- Chosen pointer location for this slice: `snapshots/current`, alongside deterministic `generation-<n>` directories.
- Deferred: WAL/checkpoint files, recovery loading beyond reading the pointer target, service/daemon, live replay, GUI, Windows API coupling, and fsync/durable flush semantics.

## 2026-07-02 Phase 02 Index-Store Current Pointer Result

- Implemented `SnapshotStore::publish_current_generation_pointer` and `SnapshotStore::read_current_generation_pointer`.
- Pointer format is strict project-owned text: `generation=<n>\n` at `snapshots/current`.
- Publishing requires the corresponding `snapshots/generation-<n>` directory and uses a same-directory `.current-generation-...` temp file with best-effort cleanup on failure.
- RED evidence: focused `ffinder-index-store pointer` failed with missing pointer APIs, `CurrentGenerationPointerParseError`, pointer error variant, and pointer I/O operation variants.
- GREEN/final verification passed: focused pointer tests passed with 4 tests and 4 filtered; full `ffinder-index-store` passed with 8 unit tests and 0 doctests; `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0; `rtk git diff --check` exited 0.
- Controller review identified the remove-before-rename fallback as an unacceptable crash window for replacing `snapshots/current`.
- Follow-up commit `9ada082` added a private Windows `MoveFileExW(MOVEFILE_REPLACE_EXISTING)` helper for current-pointer replacement, kept POSIX replacement on `std::fs::rename`, and added regression tests proving failed replacement keeps the old pointer intact.
- Controller verification after commits `ba8476b` and `9ada082` passed: focused pointer tests passed with 6 tests and 4 filtered, full `ffinder-index-store` passed with 10 tests and 0 doctests, `rtk git diff --check` exited 0, and full `scripts/verify-rust.ps1` exited 0.
- Pushed `ba8476b` and `9ada082` to `origin/phase00-01-foundation-usn-scaffold`.
- Remaining caveat: this slice does not fsync files/directories.
## 2026-07-02 - Phase 02 index-store recovery loading kickoff

Continuing Phase 02 after pushed checkpoint `dcd6d80` on `phase00-01-foundation-usn-scaffold`.

Planned TDD slice: add `SnapshotStore` API to load the current snapshot generation's exact segment files using an already-provided `SnapshotManifest` and expected schema.

Boundary: read `snapshots/current`, require it matches `manifest.generation()`, load exact files from `snapshots/generation-<n>/<logical_name>` in deterministic manifest order, then call `validate_snapshot_manifest_segments` on the owned bytes before returning.

Deferred: WAL/checkpoint files, last-known-good pointer, mutable replay, daemon/service, live replay, GUI, Windows API coupling beyond the existing private current-pointer replacement helper, serde, and third-party dependencies.

> [!warning]
> This slice intentionally loads bytes only; row-payload decode and future last-known-good/WAL recovery remain separate boundaries.

## 2026-07-02 - Phase 02 index-store recovery loading result

Implemented `SnapshotStore::load_current_snapshot_segments` plus owned `LoadedSnapshotSegments` / `LoadedSnapshotSegment` return types in `crates/index-store`.

RED: focused `ffinder-index-store load_current` failed with missing `load_current_snapshot_segments`, `CurrentGenerationMismatch`, and `SegmentFileRead`.

GREEN/final: focused `load_current` tests passed with 6 tests and 10 filtered; full `ffinder-index-store` passed with 16 unit tests and 0 doctests; `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0; `rtk git diff --check` exited 0.

> [!note]
> The load boundary reads owned segment bytes only and validates them against the provided manifest after disk reads. Last-known-good fallback, WAL/checkpoint recovery, mutable replay, service/daemon, live replay, GUI, and durable flush semantics remain deferred.

## 2026-07-02 Phase 02 Load Current Snapshot Controller Checkpoint

- Controller reran focused tests after commit `5bc3a52`: `ffinder-index-store load_current` passed with 6 tests and 10 filtered.
- Controller reran full `ffinder-index-store`: 16 tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `5bc3a52` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary such as LKG pointer handling or disk-backed WAL/checkpoint files.

## 2026-07-02 Phase 02 Index-Store LKG Pointer Kickoff

- Continuing Phase 02 after pushed checkpoint `dfc724a` on `phase00-01-foundation-usn-scaffold`.
- Scope: add a narrow filesystem-backed last-known-good generation pointer API to `crates/index-store`.
- Planned TDD: focused failing `ffinder-index-store last_known_good` tests first for publish/read, missing generation rejection with temp cleanup, pointer replacement between existing generations, and strict malformed-content parse errors.
- Pointer location: `snapshots/last-known-good`; format: `generation=<n>\n`.
- Deferred: WAL/checkpoint files, mutable replay, automatic fallback policy, daemon/service, live replay, GUI, additional Windows API coupling beyond the existing private pointer replacement helper, serde, third-party dependencies, and fsync/durable flush semantics.

> [!warning]
> This slice publishes and reads the LKG pointer only. It does not validate LKG segment bytes or choose fallback based on corruption.

## 2026-07-02 Phase 02 Index-Store LKG Pointer Result

- Implemented `SnapshotStore::publish_last_known_good_generation_pointer` and `SnapshotStore::read_last_known_good_generation_pointer`.
- LKG pointer format is strict project-owned text: `generation=<n>\n` at `snapshots/last-known-good`.
- Publishing requires the corresponding `snapshots/generation-<n>` directory and uses the same shared safe pointer replacement primitive as the current pointer.
- RED evidence: focused `ffinder-index-store last_known_good` exited 1 with missing LKG pointer APIs and LKG structured error categories.
- GREEN/final verification passed: focused `last_known_good` tests passed with 4 tests and 16 filtered; full `ffinder-index-store` passed with 20 unit tests and 0 doctests; `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0; `rtk git diff --check` exited 0.
- Remaining caveat: WAL/checkpoint files, mutable replay, automatic fallback policy, LKG segment validation, service/daemon, live replay, GUI, and fsync/durable flushing remain deferred.

## 2026-07-03 Phase 02 LKG Pointer Controller Checkpoint

- Controller reran focused tests after commit `58c8f65`: `ffinder-index-store last_known_good` passed with 4 tests and 16 filtered.
- Controller reran full `ffinder-index-store`: 20 tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `58c8f65` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary such as LKG segment validation/loading or disk-backed WAL/checkpoint files.

## 2026-07-03 Phase 02 LKG Snapshot Segment Loading Kickoff

- Continuing Phase 02 after pushed checkpoint `58c8f65` on `phase00-01-foundation-usn-scaffold`.
- Scope: add a narrow filesystem-backed `SnapshotStore::load_last_known_good_snapshot_segments` boundary in `crates/index-store`.
- Planned TDD: focused failing `ffinder-index-store load_last_known_good` tests first for deterministic owned-byte load, LKG pointer/manifest mismatch, missing generation directory, missing segment file, corrupt loaded bytes, and unsafe logical names.
- Boundary: read `snapshots/last-known-good`, require it matches `manifest.generation()`, load exact files from `snapshots/generation-<n>/<logical_name>` in deterministic manifest order, then validate with `validate_snapshot_manifest_segments`.
- Deferred: automatic fallback/recovery selection, WAL/checkpoint files, mutable replay, service/daemon, live updates, CLI/GUI, serde/new dependencies, fsync semantics, and extra Windows API coupling.

## 2026-07-03 Phase 02 LKG Snapshot Segment Loading Result

- Implemented `SnapshotStore::load_last_known_good_snapshot_segments` using the existing owned `LoadedSnapshotSegments` / `LoadedSnapshotSegment` return types.
- The loader reads `snapshots/last-known-good`, rejects pointer/manifest generation mismatch with `LastKnownGoodGenerationMismatch`, loads exact segment files in deterministic manifest order, and validates loaded bytes with `validate_snapshot_manifest_segments`.
- RED evidence: focused `ffinder-index-store load_last_known_good` exited 1 with missing `load_last_known_good_snapshot_segments` and `LastKnownGoodGenerationMismatch`.
- GREEN/final verification passed: focused `load_last_known_good` passed with 6 tests and 20 filtered; full `ffinder-index-store` passed with 26 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Remaining caveat: automatic fallback/recovery selection, WAL/checkpoint files, mutable replay, service/daemon, live updates, CLI/GUI, and durable flush semantics remain deferred.

## 2026-07-03 Phase 02 LKG Snapshot Segment Loading Controller Checkpoint

- Controller reran focused tests after commit `1cd0626`: `ffinder-index-store load_last_known_good` passed with 6 tests and 20 filtered.
- Controller reran full `ffinder-index-store`: 26 tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `1cd0626` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary such as disk-backed WAL/checkpoint files or a narrow load/save integration point.

## 2026-07-03 Phase 02 Update-Log WAL Kickoff

- Continuing Phase 02 after pushed checkpoint `1cd0626` on `phase00-01-foundation-usn-scaffold`.
- Scope: add the first narrow disk-backed update-log WAL file boundary in `crates/index-store` at `wal/update-log.ffwal`.
- Planned TDD: focused failing `ffinder-index-store wal` tests first for missing WAL reads, append/read roundtrip of all current update-log kinds, strict sequence rejection without file mutation, malformed header/version/payload rejection, checksum mismatch rejection, and practical invalid UTF-8 / unknown kind/tag rejection.
- Deferred: automatic recovery selection/fallback policy, replay application, checkpoint compaction/truncation, service/daemon, live updates, CLI/GUI, serde/new dependencies, fsync semantics, and extra Windows API coupling.

## 2026-07-03 Phase 02 Update-Log WAL Result

- Implemented `SnapshotStore::append_update_log_entries` and `SnapshotStore::read_update_log_entries` over `wal/update-log.ffwal`.
- The WAL uses strict dependency-free records with `FFWAL001` magic, version, payload length, checksum, and payload fields for sequence, snapshot generation, entry kind, item identity, rename target, and checkpoint boundary data.
- RED evidence: focused `ffinder-index-store wal` exited 1 with missing WAL APIs and structured decode/validation error variants.
- GREEN/final verification passed: focused `wal` passed with 6 tests and 26 filtered; full `ffinder-index-store` passed with 32 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Remaining caveat: recovery selection/fallback policy, replay application, checkpoint compaction/truncation, service/daemon, live updates, CLI/GUI, serde/new dependencies, and durable flush semantics remain deferred.

## 2026-07-03 Phase 02 Update-Log WAL Controller Checkpoint

- Controller reran focused tests after commit `294712b`: `ffinder-index-store wal` passed with 6 tests and 26 filtered.
- Controller reran full `ffinder-index-store`: 32 tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `294712b` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary such as a separate checkpoint-file boundary or a narrow WAL loading integration point.

## 2026-07-03 Phase 02 Checkpoint File Kickoff

- Continuing Phase 02 after pushed checkpoint `294712b` on `phase00-01-foundation-usn-scaffold`.
- Scope: add a narrow disk-backed checkpoint metadata file boundary in `crates/index-store` at `checkpoints/current.ffchk`.
- Planned TDD: focused failing `ffinder-index-store checkpoint_file` tests first for missing file reads, ordered publish/read roundtrip, replacement semantics, durable snapshot gating without mutation, and strict malformed-byte decode errors.
- Deferred: WAL truncation/compaction, replay application, automatic recovery selection/fallback policy, service/daemon, live updates, CLI/GUI, serde/new dependencies, durable flush semantics, and extra Windows API coupling beyond the existing private replacement helper.

## 2026-07-03 Phase 02 Checkpoint File Result

- Implemented `SnapshotStore::publish_checkpoint_file` and `SnapshotStore::read_checkpoint_file` over `checkpoints/current.ffchk`.
- The checkpoint file uses strict dependency-free bytes: `FFCHK001`, version `1`, payload length, checksum, checkpoint generation, durable snapshot generation, row count, and ordered `JournalCheckpoint` rows.
- Publishing rejects checkpoint generations after the durable snapshot generation before creating directories or writing temp files.
- RED evidence: focused `ffinder-index-store checkpoint_file` exited 1 with missing checkpoint-file APIs and structured decode/durability error variants.
- GREEN/final verification passed: focused `checkpoint_file` passed with 6 tests and 32 filtered; full `ffinder-index-store` passed with 38 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Remaining caveat: WAL truncation/compaction, replay application, automatic recovery selection/fallback policy, service/daemon, live updates, CLI/GUI, serde/new dependencies, and durable flush semantics remain deferred.

## 2026-07-03 Phase 02 Checkpoint File Controller Checkpoint

- Controller reran focused tests after commit `fa44cda`: `ffinder-index-store checkpoint_file` passed with 6 tests and 32 filtered.
- Controller reran full `ffinder-index-store`: 38 tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `fa44cda` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary such as a narrow WAL/checkpoint load integration point or crash-order test boundary.

## 2026-07-03 Separate-Agent Usage Limit Blocker

- Attempted to continue with a single `gpt-5.5 high` worker for the next planned read-only recovery observation boundary.
- Worker `019f26e0-bb96-7273-bdb3-66fc4da4d3e0` errored before producing changes because the multi-agent usage limit was reached; reset was reported as July 8, 2026 10:42 PM.
- Controller closed the errored worker; no separate agents remain active.
- Repository remained clean and synced at `4e52824`.
- Next when unblocked: implement `SnapshotStore` recovery input observation in a separate worker, or proceed locally only if the user explicitly lifts the separate-agent-only constraint.

## 2026-07-03 Phase 02 Recovery Observation Local Override

- User explicitly allowed continuing in the controller agent instead of a separate worker.
- Scope: add a narrow read-only `SnapshotStore::observe_current_recovery_inputs` boundary that loads current snapshot bytes, optional checkpoint metadata, WAL entries, and computes `UpdateLogReplayPlan`.
- RED evidence: focused `ffinder-index-store observe_recovery` exited 1 with missing `observe_current_recovery_inputs` and `CheckpointDurableSnapshotMismatch`.
- Implemented owned `ObservedRecoveryInputs` plus a checkpoint durable/current snapshot mismatch error.
- GREEN/final verification passed: focused `observe_recovery` passed with 5 tests and 38 filtered; full `ffinder-index-store` passed with 43 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Pushed `9cc6a78` to `origin/phase00-01-foundation-usn-scaffold`.
- Remaining caveat: applying WAL entries, mutable replay integration, fallback selection between current/LKG/rebuild, WAL truncation/compaction, service/daemon, live updates, CLI/GUI, and durable flush semantics remain deferred.

## 2026-07-03 Phase 02 Replacement Crash-Order Regression

- Continued Phase 02 after pushed checkpoint `81850e4` with a narrow replacement crash-order regression boundary in `crates/index-store`.
- Scope: failed replacement of `snapshots/last-known-good` and `checkpoints/current.ffchk` should preserve the previous durable file and remove temp files.
- RED evidence: focused `ffinder-index-store failed_replacement` exited 1 with missing `publish_last_known_good_generation_pointer_with_replacer` and `publish_checkpoint_file_with_replacer`.
- Implemented private replacement-injection helpers for the LKG pointer and checkpoint file publish paths; public APIs delegate through the existing replacement functions.
- GREEN/final verification passed: focused `failed_replacement` passed with 2 tests and 43 filtered; focused `last_known_good_pointer_failed_publish` passed with 1 test and 44 filtered; full `ffinder-index-store` passed with 45 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Pushed `4af892f` to `origin/phase00-01-foundation-usn-scaffold`.
- Remaining caveat: applying WAL entries, mutable replay integration, fallback selection between current/LKG/rebuild, WAL truncation/compaction, service/daemon, live updates, CLI/GUI, and durable flush semantics remain deferred.

## 2026-07-03 Phase 02 Publish-As-Current Integration

- Continued Phase 02 after pushed checkpoint `edd1b7c` with a narrow load/save integration boundary in `crates/index-store`.
- Scope: publish a validated snapshot generation and advance `snapshots/current` through one API, then load it back through the existing current loader.
- RED evidence: focused `ffinder-index-store publish_current_snapshot_generation` exited 1 with missing `publish_current_snapshot_generation`.
- Implemented `SnapshotStore::publish_current_snapshot_generation` as a thin composition of validated generation publish plus current-pointer publish.
- GREEN/final verification passed: focused `publish_current_snapshot_generation` passed with 2 tests and 45 filtered; full `ffinder-index-store` passed with 47 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Pushed `6794d6f` to `origin/phase00-01-foundation-usn-scaffold`.
- Remaining caveat: recovery fallback selection, replay application, mutable replay integration, WAL truncation/compaction, service/daemon, live updates, CLI/GUI, and durable flush semantics remain deferred.

## 2026-07-03 Phase 02 Publish-As-Last-Known-Good Integration

- Continued Phase 02 after pushed checkpoint `28392f8` with a narrow LKG load/save integration boundary in `crates/index-store`.
- Scope: publish a validated snapshot generation and advance `snapshots/last-known-good` through one API, then load it back through the existing LKG loader.
- RED evidence: focused `ffinder-index-store publish_last_known_good_snapshot_generation` exited 1 with missing `publish_last_known_good_snapshot_generation`.
- Implemented `SnapshotStore::publish_last_known_good_snapshot_generation` as a thin composition of validated generation publish plus LKG pointer publish.
- GREEN/final verification passed: focused `publish_last_known_good_snapshot_generation` passed with 2 tests and 47 filtered; full `ffinder-index-store` passed with 49 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Pushed `56f3b46` to `origin/phase00-01-foundation-usn-scaffold`.
- Remaining caveat: recovery fallback selection, replay application, mutable replay integration, WAL truncation/compaction, service/daemon, live updates, CLI/GUI, and durable flush semantics remain deferred.

## 2026-07-03 Phase 02 Recovery Selection

- Continued Phase 02 after pushed checkpoint `6112242` with a read-only snapshot recovery selection boundary in `crates/index-store`.
- Scope: select current when valid, fall back to LKG on current load failure, and return rebuild when no valid snapshot candidate remains.
- RED evidence: focused `ffinder-index-store select_recovery_snapshot` exited 1 with missing `select_recovery_snapshot_segments` and `SnapshotRecoverySelection`.
- Implemented `SnapshotStore::select_recovery_snapshot_segments` plus `SnapshotRecoverySelection`, preserving structured load errors in fallback/rebuild decisions.
- GREEN/final verification passed: focused `select_recovery_snapshot` passed with 3 tests and 49 filtered; full `ffinder-index-store` passed with 52 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Pushed `61744c4` to `origin/phase00-01-foundation-usn-scaffold`.
- Remaining caveat: WAL replay application, mutable replay integration, WAL truncation/compaction, service/daemon, live updates, CLI/GUI, and durable flush semantics remain deferred.

## 2026-07-03 Phase 05 Persisted Replay Publication

- Continued Phase 05 after pushed checkpoint `9162553` with persisted replay publication in `crates/index-store`, pushed as `847aa56`.
- Scope: decode loaded current snapshot segments, apply a `JournalReplayBatch` through `MutableSnapshotModel`, publish the replayed current generation, then publish the replay checkpoint only after the durable generation exists.
- Added an up-to-date path that reuses the existing generation and publishes only the checkpoint instead of rewriting an existing `generation-<n>` directory.
- RED evidence: focused `ffinder-index-store phase05_persisted_replay_publishes_generation_before_checkpoint` failed on missing `publish_replayed_current_snapshot_generation`; focused `phase05_persisted_replay_up_to_date_publishes_checkpoint_without_rewriting_generation` failed with `GenerationAlreadyExists` before the no-op branch was restored.
- GREEN/final verification passed: focused `ffinder-index-store phase05_persisted_replay` passed 2 tests; full `ffinder-index-store` passed 61 tests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Remaining Phase 05 work: dirty-volume state publication from live mismatch handling, service-hosted live journal reader loop, directory descendant path-cache invalidation, and high-change-rate stress tests.

## 2026-07-03 Phase 05 Dirty Replay Outcome Publication

- Continued Phase 05 with a narrow dirty-state publication helper in `crates/index-store`, pushed as `39044ec`.
- Added `SnapshotStore::publish_dirty_volume_state_from_replay_outcome`, which persists `DirtyVolumeState` only when the replay cycle returns `JournalReplayCycleOutcome::Dirty`.
- Applied and up-to-date replay outcomes are accepted as no-ops for the dirty-state file.
- RED evidence: focused `ffinder-index-store phase05_dirty_replay_outcome` failed on missing `publish_dirty_volume_state_from_replay_outcome`.
- GREEN/final verification passed: focused dirty and non-dirty replay outcome tests passed; full `ffinder-index-store` passed 63 tests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Remaining Phase 05 work: service-hosted live journal reader orchestration, service-visible status refresh after dirty-state publication, directory descendant path-cache invalidation, and high-change-rate stress tests.

## 2026-07-04 Phase 05 Daemon Live Replay Orchestration

- Added `crates/daemon` as the orchestration crate over `core-model`, `index-store`, `ipc`, `query-engine`, and `winfs-usn`, pushed as `c02a2d5`.
- Added `LiveReplayVolume`, `run_live_replay_tick`, and `run_live_replay_loop`.
- Dirty journal mismatch publishes durable dirty-volume state and returns `ServiceState` with rebuild-required volume status.
- Applied replay loads current snapshot segments, publishes the replayed current generation, advances the replay checkpoint, and returns fresh service status.
- The bounded loop rejects zero limits and has stress coverage for 64 applied change ticks without accumulating per-record history.
- Added `fetch_replay_batch_from_usn_journal`, which uses safe `winfs-usn` journal-read options and bounded collection before mapping owned USN records into replay records.
- RED evidence: focused `ffinder-daemon` failed on missing live replay APIs; focused adapter test failed on missing `fetch_replay_batch_from_usn_journal`.
- GREEN/final verification passed: focused `ffinder-daemon` passed 5 tests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Phase 05 daemon checkpoint is pushed. Optional elevated/manual NTFS smoke remains outside this non-elevated controller shell.
## 2026-07-04 - Phase 06 CLI and automation kickoff

- Started Phase 06 from `docs/implementation-phases/06-cli-and-automation.md`.
- Decision: search output modes need service-provided paths, so the first slice extends the Phase 03/04 search result contract from item IDs to result rows carrying `ItemId` plus path.
- RED evidence from the previous checkpoint: focused `ffinder-query-engine evaluator` and `ffinder-ipc service_core_runs_search_against_phase03_query_engine` failed on missing `SearchResultRow`/`rows`.
- Current focused GREEN evidence: `ffinder-query-engine evaluator` passed 4 tests and `ffinder-ipc service_core_runs_search_against_phase03_query_engine` passed 1 test after adding result rows.
- Added IPC protocol roundtrip coverage for search rows, rebuild request/response, and permission-denied error code.
- Added `docs/superpowers/plans/2026-07-04-phase06-cli-and-automation.md`.
- Added `crates/ffinder-cli/tests/automation_cli.rs` with fake-service coverage and a Windows named-pipe dev-server smoke test.
- Implemented CLI `status`, `volumes`, `search`, and `rebuild`; stable exit codes; human/JSON/CSV/path output; service-unavailable mapping; rebuild `--force`; and timeout-triggered cancellation request behavior.
- Added `docs/18_cli_reference.md` and linked it from `docs/README.md`.
- Verification: focused `ffinder-ipc` passed; focused `ffinder-cli` passed with 12 automation tests and 7 scan tests; `rtk git diff --check` exited 0; full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Pushed Phase 06 implementation as `6bfda1b` on branch `phase00-01-foundation-usn-scaffold`.
- Deferred to later phases: production service installation/SCM hosting, installer smoke tests, and hardened asynchronous Ctrl+C cancellation policy.

## 2026-07-04 - Phase 06 negotiation and Ctrl+C hardening

- Reopened Phase 06 to close two remaining gaps before Phase 07 handoff.
- RED evidence: focused `ffinder-cli --test automation_cli` failed on missing `CliCancellationSignal` and `run_with_ipc_and_cancellation`.
- Added explicit IPC protocol negotiation before service-backed CLI commands.
- Added safe Ctrl+C console handler wiring through the `ctrlc` crate plus an injectable `CliCancellationSignal` test boundary.
- Added CLI coverage proving negotiation precedes command requests and Ctrl+C-triggered search cancellation sends a `Cancel` request with a cancellation ID.
- Updated `docs/18_cli_reference.md` and `docs/implementation-phases/06-cli-and-automation.md`.
- Focused GREEN evidence so far: `ffinder-cli --test automation_cli` passed 13 tests.
- Final verification: focused `ffinder-cli --test automation_cli` passed 13 tests; focused `ffinder-cli --test scan_cli` passed 7 tests; `rtk git diff --check` exited 0; full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Pushed Phase 06 hardening as `fb274c4`.

## 2026-07-07 - Service Host Config Foundation

- Continued remaining-work remediation Track 1 Task 1.1 with TDD.
- RED evidence: focused `ffinder-service-host --test config` failed on missing `ServiceHostConfig`, `ServiceHostConfigError`, and `default_folder_root_config_path`.
- Implemented `crates/ffinder-service-host` with a config parser for `--pipe`, `--folder-root-config`, and `--request-limit`, validating project-owned `ffinder-*` pipe segments through `ffinder-ipc`.
- Added the `ffinder-service-host` binary entry point that parses configuration and reports startup argument errors.
- GREEN/final verification: focused config tests passed 3 tests; focused service-host clippy passed; `rtk cargo fmt --all` passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: Track 1 Task 1.2, a bounded named-pipe service loop over persisted folder-root config.

## 2026-07-07 - Bounded Service Host Loop

- Continued remaining-work remediation Track 1 Task 1.2 with TDD.
- RED evidence: focused `ffinder-service-host --test serve` failed on missing `run_service_host_request_count`.
- Implemented `run_service_host_once`, `run_service_host_request_count`, `ServiceHostReport`, and `ServiceHostError`.
- The service host builds `ServiceCore::with_folder_root_config_file` from the configured persisted folder-root config path and serves bounded named-pipe requests through the existing IPC transport.
- Updated the binary entry point to run the bounded loop, using `--request-limit` when provided.
- GREEN/final verification: focused serve test passed 1 test; full `ffinder-service-host` tests passed 4 tests; focused service-host clippy passed; `rtk cargo fmt --all` passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: Track 1 Task 1.3, package `ffinder-service-host.exe` in portable release artifacts with honest non-installed service metadata.

## 2026-07-07 - Service Host Portable Packaging

- Continued remaining-work remediation Track 1 Task 1.3 with TDD.
- RED evidence: `scripts/test-release-packaging.ps1` failed because release metadata did not label the service host as included.
- Updated `scripts/package-release.ps1` to build and copy `ffinder-service-host.exe` into portable ZIP artifacts.
- Added release metadata `service-host=included` while keeping `msi=not-built` and `service-installer=not-included`.
- Updated user, admin, and known-limitations docs to explain explicit foreground service-host testing and the absence of installed Windows service lifecycle.
- GREEN/final verification: packaging test passed; real temp-output package build with `-NoMsi` produced ZIP/checksums/metadata; `rtk cargo fmt --all` passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: Track 2.1, add a pure Windows service lifecycle planning model. MSI workflow polish remains deferred by user direction.

## 2026-07-07 - Service Lifecycle Planning Model

- Continued remaining-work remediation Track 2 Task 2.1 with TDD.
- RED evidence: focused `ffinder-service-host --test lifecycle_plan` failed on missing `ServiceLifecycleAction`, `ServiceLifecycleError`, and `plan_service_lifecycle_action`.
- Implemented pure lifecycle planning types for install/start/stop/uninstall actions around the packaged `ffinder-service-host` executable and config path.
- The planner validates absolute executable/config paths and does not touch the filesystem or call the Windows Service Control Manager.
- Updated admin and remaining-work docs to show that the pure planner exists while SCM adapter wiring remains open.
- GREEN/final verification: focused lifecycle tests passed 4 tests; full `ffinder-service-host` tests passed 8 tests; focused service-host clippy passed; `rtk cargo fmt --all` passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: Track 2.2, add a Windows-only SCM adapter behind a safe boundary.

## 2026-07-07 - Windows SCM Adapter Boundary

- Continued remaining-work remediation Track 2 Task 2.2 with TDD.
- RED evidence: focused `ffinder-service-host --test scm_adapter` failed on missing `ServiceManager`, `ServiceManagerError`, and `WindowsServiceManager`.
- Implemented pure SCM helper coverage for quoted service binary path construction, lifecycle action validation, and Win32 operation/code error mapping.
- Implemented Windows-only SCM FFI for install/start/stop/uninstall behind `WindowsServiceManager`, with private handles and RAII close behavior.
- Added ignored live SCM smoke coverage for elevated install/uninstall and ADR 0002 for the unsafe boundary.
- GREEN/final verification: focused SCM adapter tests passed 3 tests with 1 ignored live smoke; full `ffinder-service-host` tests passed 11 tests with 1 ignored; focused service-host clippy passed; `rtk cargo fmt --all` passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: Track 2.3, add a manual SCM smoke checklist.

## 2026-07-07 - Manual SCM Smoke Checklist

- Continued remaining-work remediation Track 2 Task 2.3.
- Added elevated SCM adapter smoke instructions to the alpha release checklist, including artifact placement, config directory setup, ignored adapter test execution, and future `sc.exe query/start/stop/delete` commands.
- Added troubleshooting guidance for SCM smoke failures and stale service registrations.
- Identified and recorded a sharper blocker: current `ffinder-service-host.exe` is a foreground host, not a true Windows service entry point, so start/stop/reboot-start behavior cannot be claimed until it reports status to SCM.
- Updated remaining-work inventory to track the true service entrypoint prerequisite.
- Verification: `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: add a true Windows service entrypoint for SCM start/stop, then run or document elevated smoke evidence.

## 2026-07-07 - Windows Service Entrypoint

- Continued remaining-work remediation Track 2 service-entrypoint mitigation with TDD.
- RED evidence: focused `ffinder-service-host` tests failed on missing `--windows-service` config support and missing pure Windows service runtime status APIs.
- Implemented `--windows-service` parsing and updated SCM service binary path construction to register that mode.
- Added a Windows-only service runtime boundary using `StartServiceCtrlDispatcherW`, `RegisterServiceCtrlHandlerW`, and `SetServiceStatus`, with pure pending/running/stopped status mapping tests.
- The service runtime hosts the existing named-pipe service loop and accepts stop/shutdown control notifications, but elevated live SCM smoke has not been run from this shell.
- GREEN/final verification: focused service-host tests passed 14 tests with 1 ignored live smoke; focused service-host clippy passed; `rtk cargo fmt --all` passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: run the clean-machine elevated SCM smoke checklist and record install/query/start/stop/delete evidence; then harden graceful stop/cancellation for active IPC work if needed.

## 2026-07-07 - Folder Watcher Runtime Boundary

- Continued remaining-work remediation Track 3.1 while avoiding MSI/installer workflow.
- RED evidence: focused `ffinder-daemon --test folder_watch_runtime` failed on missing folder watcher runtime APIs.
- Implemented `FolderWatcherEvent`, `FolderWatcherRuntime`, `ScriptedFolderWatcherRuntime`, bounded poll limits, poll reports, and `dispatch_folder_watcher_poll_once`.
- The new daemon boundary dispatches polled events through existing `ServiceCore` `FolderRootWatchEvent` requests and rejects oversized polls before mutating service state.
- GREEN evidence so far: focused watcher runtime tests passed 2 tests; focused daemon clippy passed.
- Remaining in Track 3.1: live OS watcher adapter and service-host watcher loop hosting.

## 2026-07-07 - Folder Reconciliation Scheduler Boundary

- Continued remaining-work remediation Track 3.2 while avoiding MSI/installer workflow.
- RED evidence: focused `ffinder-daemon --test folder_reconciliation_scheduler` failed on missing reconciliation scheduler APIs.
- Implemented `FolderReconciliationScheduler`, fake-time due-root selection, `FolderReconciliationTickLimits`, bounded dispatch reports, and forced `ServiceCore` `FolderRootReconcile` dispatch.
- The scheduler rejects zero limits and oversized due-root sets before dispatching, so it cannot spin through unbounded reconciliation work in one tick.
- GREEN evidence so far: focused scheduler tests passed 3 tests; focused daemon clippy passed.
- Remaining in Track 3.2: production service-host loop hosting for the scheduler.

## 2026-07-07 - Windows Folder Watcher Adapter Boundary

- Continued remaining-work remediation Track 3.1 with the live Windows watcher adapter boundary.
- RED evidence: focused `ffinder-daemon --test folder_watch_runtime` failed on missing `FileNotifyParseError`, `parse_file_notify_information`, `WindowsFolderWatcherConfig`, `WindowsFolderWatcherError`, and `WindowsFolderWatcherRuntime`.
- Implemented a safe `FILE_NOTIFY_INFORMATION` parser with malformed-header, malformed-offset, odd-name-length, UTF-16, and unknown-action errors.
- Implemented `WindowsFolderWatcherRuntime` using private `CreateFileW`/`ReadDirectoryChangesW` FFI and a private RAII directory handle; raw handles and OS buffers do not cross the public boundary.
- Added ignored live watcher smoke coverage and ADR 0003 for the unsafe boundary.
- GREEN evidence so far: focused watcher runtime tests passed 6 tests with 1 ignored live smoke; the ignored temp-directory live watcher smoke passed when run explicitly; focused daemon clippy passed after internal `&Path` cleanup.
- Remaining in Track 3.1: service-host watcher loop hosting and live network/removable validation.

## 2026-08-23 - Task 10 Task 4 named-hardware evidence

- Ran the focused baseline script test, format check, whitespace check, and full `scripts/verify-rust.ps1`; each exited 0 with the rustup stable MSVC toolchain.
- Captured `artifacts/v1-baseline/2026-08-23/v1-baseline.json` and `v1-baseline.md` for `ASUS-ROG-Strix-G713QM-Ryzen-9-5900HX`.
- The four deterministic gates passed. Startup/query are explicit failed exit-3 service-unavailable observations with no timings; the recaptured artifact measures memory at a provisional 8.562 MiB peak over 67 samples; indexing/reconciliation are explicit no-probe skips with `sample_count: 0`. Closeout verification passed: focused baseline test, `cargo fmt --all -- --check`, `git diff --check`, and stable-MSVC verifier all exited 0; the verifier reported 82 result suites, 535 passed, 0 failed, and 6 ignored.
- Reviewed the raw files: metadata, units, samples, failure/skip states are present; no user search-result rows, profile payloads, or logs were captured. ReFS, network-share, removable-root, and large-folder evidence remains manual and unavailable.
