---
project: FFinder
updated: 2026-07-02
---

# Session Log

## 2026-07-03 Phase 05 Dirty Replay Outcome Publication

- Continued Phase 05 with a narrow dirty-state publication helper in `crates/index-store`, pushed as `39044ec`.
- Added `SnapshotStore::publish_dirty_volume_state_from_replay_outcome`, which persists `DirtyVolumeState` only when the replay cycle returns `JournalReplayCycleOutcome::Dirty`.
- Applied and up-to-date replay outcomes are accepted as no-ops for the dirty-state file.
- RED evidence: focused `ffinder-index-store phase05_dirty_replay_outcome` failed on missing `publish_dirty_volume_state_from_replay_outcome`.
- GREEN/final verification passed: focused dirty and non-dirty replay outcome tests passed; full `ffinder-index-store` passed 63 tests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Remaining Phase 05 work: service-hosted live journal reader orchestration, service-visible status refresh after dirty-state publication, directory descendant path-cache invalidation, and high-change-rate stress tests.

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

## 2026-12-21 19:36 Release readiness
Reviewed 39d39c4. See docs/36_release_readiness.md. Rust verification and packaging passed. Reproduced scheduler starvation and failed-write state divergence. No source fixes or live installation.

## 2026-12-21 20:47 Root correctness
R1/R2 and bounded watcher buffering implemented locally. 453 tests passed with strict Clippy and formatting. See docs/36_release_readiness.md for remaining gates.

## 2026-12-21 21:03 Private search preview
Owner-only pipe, client and server identity checks, LOCALAPPDATA defaults, ZIP-only release and packaged documentation. 456 passed, six ignored. Optimized ZIP same-account search smoke passed. Two-account checks pending.

## 2026-12-21 21:30 Phase 3 reliability
Background scanning, active cancellation, watcher registration, UTC date filters, partial coverage and diagnostics. 463 tests passed with 7 ignored. See docs/34_v1_baseline_results.md for two live runs. Optimized ZIP passed extended smoke checks.

## 2026-12-21 21:53 Phase 4 hardening
467 tests passed, eight ignored. New live stress fixture found Windows path separators and local HUD validation found the hidden redraw issue. Fixed both. See docs/34_v1_baseline_results.md for short-run results. VM stayed off and no eight-hour run was launched.

## 2026-12-21 22:12 Phase 5 tray and candidate
Custom tray, metadata, background removal and candidate checklist. Local previous/current/previous ZIP rollback passed for settings and search. 473 tests passed. Direct notification-area interactions remain open.

## 2026-12-21 22:32 Phase 6 usability and security checks
Applied approved UI plan. Verified 482 tests, packaged preview, junction fixture and local rollback. See docs/37_phase6_validation.md.

## 2026-12-21 23:00 Phase 7 local qualification
Independent AI review findings remediated and rechecked. See docs/38_phase7_qualification.md. 494 default tests passed, three opt-in tests passed separately. ZIP and metadata verified. Machine VM and overnight run left off.

## 2026-12-21 23:10 Live search
120 ms edit debounce, cancel prior work and retain latest input. Four regression tests and live GUI checks passed. Private-preview.8 packaged and verified.

## 2026-12-22 07:09 Live result refresh
Private-preview.9. Verified standing filtered search during create and rename. Regression tests cover reconnect, Stop, selection and empty matches.

## 2026-12-22 08:09 Phase 10 indexing and persistence
Verified and saved 8dccf76 before Phase 10. Local implementation ab98845. User chose per-user default caching with clear and disable. See docs/39_index_scalability_and_persistence.md. 518 default tests passed. VM and overnight run left off.


## 2026-12-22 Phase 11

Phase 11 committed locally as 3fa869f. [Crash recovery evidence](../docs/40_crash_recovery.md). Interrupted cache clear and disable resume before restore. A locked obsolete snapshot cannot block invalidation of another root. Formatting, strict Clippy and 525 tests passed with 11 ignored. Both optimized crash tests passed with ten forced service stops. ZIP hashes, smoke, packaging fixture and clean Preview 10 to 11 to 10 rollback passed. No push or deployment. Phase 12 security and compatibility review. Check cache permissions and downgrade behavior with pending markers using isolated fixtures. Keep VM off and overnight tests stopped.


## 2026-12-22 Phase 12 local checks

Phase 12 local checks committed as 14adf3d. [Security and compatibility report](../docs/41_local_security_and_compatibility.md). Enabled cache policies migrate to v2. Use Disable and clear before downgrading. 527 passed, 11 ignored. Both optimized crash tests passed. Recovered three zero-filled docs and regenerated package metadata after interruption. Verified package hashes and rollback to both Preview 10 and 11 with blocked and completed cleanup. Phase 13 short local performance checks only. Keep the VM off and do not start an overnight test.


## 2026-12-22 Phase 13

Phase 13 local work committed as 52a4522. [Drive setup and local performance](../docs/42_setup_and_performance.md). User chose fixed drives preselected and removable drives optional. Confirm before saving paths and exclusions. Existing locations untouched. 530 tests passed, 11 ignored using target/phase13-check after stale MSVC symbols failed. Optimized crash and setup tests passed. 100k-file warm p95 16.25 ms. Nine roots, 816 searches, 13 cycles. ZIP hashes and blocked subfolder recovery verified. Phase 14 UX and accessibility. Check actual tray setup, keyboard, screen reader and display scaling with disposable profiles. Keep VM off, no overnight workload and no enrolling personal drives.


## 2026-12-22 Phase 14

Preview 14 committed locally as 8da4e6b. [Reindex and scale](../docs/43_reindex_and_scale.md). Settings Reindex forces each configured location and reports warnings. Compact rows support two million synthetic short paths within the shared budget. 534 passed, 11 ignored. Four optimized service tests, 2M synthetic build and restore, 500k long-path replacement, ZIP hash and live cleanup checks passed. No personal drives scanned. Continue physical UX and accessibility qualification of first-run setup and Reindex. Keep VM off, no overnight workload and no enrolling personal drives.


## 2026-12-22 Phase 15

Preview 15 committed locally as d6b5da7. [Desktop review](../docs/44_desktop_qualification.md). Compact results, restored search focus, arrow navigation, Escape and zoom-independent geometry. 535 passed, 11 ignored. Four optimized service tests and ZIP smoke passed. Live setup, Tab, Reindex, zoomed selection and tray close/relaunch checked with temporary files. Phase 16 local packaging and installer upgrade readiness. Keep VM off, no overnight workload and no enrolling personal drives. Track remaining tray icon, Explorer and assistive technology checks.


## 2026-12-22 Phase 16

Preview 16 committed locally as 800c1ea. [Per-user installer and audit](../docs/45_installer_readiness.md). Machine-wide fixture retired. ZIP only for private testing. No installation or push. 535 passed, 11 ignored. Four optimized service tests, six MSI database versions, actual 22-file MSI payload, ZIP hashes and 15 to 16 to 15 rollback passed. Updated RustSec database, resolved four of six findings. Two quick-xml matches outside Windows tree remain. Prepare isolated lifecycle checks for login startup cleanup, real MSI install, downgrade, uninstall and reinstall. Keep VM off, no overnight workload and no host install unless instructions change.


## 2026-12-22 Phase 17

Private Preview 17 committed locally as 8d160f3. [MSI lifecycle](../docs/46_installer_lifecycle.md). Installed startup is an optional MSI feature with separate ownership. ZIP only for users. 536 passed, 11 ignored. Four optimized service tests, seven database fixtures, checksum and reversed pair rejection, two real-payload preflights and 16 to 17 to 16 portable rollback passed. No live MSI installation. Next installation milestone requires a disposable clean guest. Keep VM off, no overnight workload and no host install unless instructions change. Safe local work includes remaining dependency and security review.


## 2026-12-22 Live host test

[Live host qualification](../docs/46_installer_lifecycle.md) at 3fccfb1. User authorized one temporary MSI lifecycle on this PC. Both packages contained Preview 17 binary 8d160f3. VM stayed off. 536 passed, 11 ignored, four optimized integration tests passed. Live install, upgrade, explicit downgrade rejection, uninstall, reinstall and final uninstall verified. Test settings preserved then moved out of the active profile to local temporary evidence. Verify actual replacement across different executable builds, locked-file handling and repair in an isolated environment. No unattended overnight run or VM startup authorized.


## 2026-12-22 Phase 18

Preview 18 at 2f523f5. [Distinct executable upgrade and repair](../docs/47_upgrade_and_repair.md). New startup status verifies the actual installed sign-in command. 537 passed, 11 ignored. Four optimized service tests and eight MSI database checks passed. Live 17 to 18 upgrade, installed binary lock preflight, locked MSI failure 1619, repair, blocked downgrade, reinstall, uninstall and portable rollback verified. Clean host confirmed. Focus on release gates still testable locally. Running-app replacement and mid-transaction failure tests can affect reboot state and should use an isolated guest. No unattended overnight run or VM startup authorized.


## 2026-12-22 Phase 19

Phase 19 at c65e904. [Endurance measurements](../docs/48_endurance_and_resources.md). Service-only resource sampling and restart verification. Preview 18 binary unchanged. 537 active tests passed, 11 ignored. 361 s churn, 75 s idle, 61 cycles, 3,852 searches, p95 38.45 ms, worst convergence 6.214 s, peak working set 23.54 MiB. All 9,216 files verified before and after restart. Follow-up confirmed nine snapshots. No workload left running. Full eight-hour run requires a change to the prior short-run instruction. Keep VM off. Separate remaining release gates include two-account isolation, clean OS tests, actual sign-in and trusted signing.


## 2026-12-22 Phase 20

Preview 20 code d74565d. [Publisher and security review handoff](../docs/49_publisher_readiness.md) at 7c1764f. AI review and guard fixes landed. No human approval or signature. 539 active tests passed, 11 ignored. Four optimized integration tests and packaging passed. All 24 extracted ZIP files matched. SignTool accepted six Microsoft runtime DLLs. Official mode rejected unsigned application. Confirm scope if user meant all four checks. Obtain independent human review and approved signing identity. No credentials in chat. Keep VM off and no overnight workload pending explicit instruction.

## 2026-12-22 Repository preservation

Both branches started at 39d39c4 on origin. Verified the prior main tip f579bc1 and Preview 20 handoff 7c1764f on separate origin branches. The prior main history includes task10-quality-baselines. No binaries or release artifacts were published.

## 2026-12-22 Main branch selection

The user approved Preview 20 for main after both histories were backed up. Retain the previous main tip f579bc1 and the Preview 20 tree 2073615 in the ancestry. The only changes to the chosen tree are these progress notes. No release tag or deployment requested.


## 2026-12-22 Preview 20 installer

Built the unsigned per-user Preview 20 MSI for local evaluation at target/phase20-installer/FFinder-0.0.0-private-preview.20-windows-x64.msi from the verified Preview 20 binary. All 22 payload files, MSI database, SHA-256 and read-only 18 to 20 preflight passed. No installation or publication.


## 2026-12-22 Phase 21

Preview 21 at 533b349 on the audit worktree. [Live file browsing](../docs/50_live_file_list.md). Empty search lists files by full path with 100-row virtual paging and a provisional first-scan view. 546 passed, 11 ignored. Real process paging, exclusion, change and restart checks passed. Cold scan returned growing counts. Automated wheel tests passed at two widths. All 22 MSI files verified. Preview 20 to 21 read-only preflight passed. Get feedback on Preview 21 and confirm real desktop scrolling when Windows is unlocked. Upgrade both GUI and host together. Do not stop or change the user installation without approval.


## 2026-12-23 Audit quick wins

Checked the audit's first-priority items against the code, then implemented them test-first. A finished search now signals an auto-reset event instead of waiting for the 5 ms poll. Scans and snapshot retirement still poll. Query evaluation stops one match past the page, normalizes predicates once, and uses trigrams for path:. The CLI accepts -term and --, but still rejects unknown long options so typos do not become search text. Nine crates without unsafe code now forbid it. 554 passed, 11 ignored. Warm search p95 16.259 ms before, 0.251 ms after. Committed on the audit branch.


## 2026-12-23 Incremental watcher design

The user approved an overlay design with full scans for folder changes. The 2 s watcher tick adds to the 1.5 s scan, so the plan includes a wake signal. Spec and six-task plan are in docs/superpowers. The plan's code has not been compiled.


## 2026-12-23 Incremental file edits

Implemented the approved overlay plan in five code commits. A 300-round random edit test matches a fresh scan each round. The live host test passed ten repeats. The first benchmark run missed the 500 ms target because its rename falls inside the startup catch-up scan, so renames after startup are now measured separately and meet it. The earlier early-exit commit had made the cancel test unreliable: its query now filled a page and finished before the cancel arrived. The test query was corrected and passed 20 debug and 10 release repeats.


## 2026-12-23 Preview 22 build

Built the unsigned per-user Preview 22 MSI and ZIP in target/phase22-installer from 6a8389c. Checksums, MSI database, payload comparison and the read-only 21 to 22 preflight were checked. Not installed or published. The user also asked for opt-in updates from GitHub releases. The design is awaiting a decision.


## 2026-12-23 Update notice

The user chose a project-owned signing key and approved the notice. Recorded ADR 0007, added opt-in daily checks through the Windows curl.exe, and stamped release versions into the executable. A local server test confirms no request before consent and one per day. Built Preview 23 without installing it. The signing key was not created.


## 2026-12-23 Public repository and signed updates

Published the project in a new public repository after rewriting history to remove a personal email address. Added signed update installation. Rehearsing it exposed an older bug: about one in twenty tray starts never started the background service, because the child process inherited dead console handles. After the fix, 138 starts had no failure.


## 2026-12-23 Release 0.4.0 and sorting

Published 0.4.0 with the signing key of the publisher. Added sorting by every column in the service, so it covers the whole index, and decimal size units. The protocol is now version 5 and still reads older messages.


## 2026-12-23 Release 0.4.1 and the first real update

Published 0.4.1. An installed 0.4.0 found it, downloaded it, checked the signature, installed it and restarted. Folder settings were unchanged. Automatic installation is not tested with a public release yet.

## 2026-12-23 - Smooth window and update notifications

- Moved window drawing from OpenGL to Direct3D 12 (ADR 0008). The window position is saved once after a move instead of on every frame.
- The path column fills the free width, dragged column widths stay, and the next rows load before they are needed.
- Removed two spinners that redrew the window constantly or moved the header.
- A Windows notification announces each new version once. Checked with the real notification and its click.
- Starting in the tray no longer leaves the window open. It is still visible for about 15 ms.
- Checks: 595 tests passed, 12 ignored; workspace lint and release packaging passed.
- The computer restarted during a build. Windows named the network adapter driver `rtux64w10.sys`. No project files were damaged.

## 2026-12-23 - Folder changes without full scans

- Created, renamed and deleted folders update the index on their own.
- Real drives showed endless full scans of the system drive. Causes: denied files, short names and a full index budget. All three are fixed.
- With all fixes, 529 of 530 small updates were applied in four minutes. After the first scans, processor use was about a quarter of one core and memory about 945 MB.
- 598 tests and the packaging check passed. Not run: a longer endurance run with the final code.

## 2026-12-23 - File times and scan cost

- Added the time to the modification date and a new creation time column. `modified:` filters now use local days.
- One full pass over three drives: 9.9 million files, 1.7 million folders, 8 million file system calls, 1.5 GB of folder listings, at least 568 MB read from disk.
- Reading folders with eight threads instead of one took 1.0 s instead of 6.0 s for 477,000 files, at about the same total work.
- The change journal of the system drive, 309,000 records over three hours, was read in 0.1 s without administrator rights. Finding its 5,020 folders took 0.4 s.

## 2026-12-23 - Release 0.4.3 and the change journal

- Published 0.4.3.
- Scheduled checks read the change journal without administrator rights (ADR 0009). Full scans remain for each start, once a day, and when the journal cannot tell.
- The random edit test now also compares an index that learns only from the journal with a fresh scan.
- Real drives, checks every minute for the test: system drive 0.8 to 1.3 s per check, full scan 32 to 74 s. The third drive does not fit into the index. Its failed scans fell from 239 in 220 s to 3 in 130 s after adding a pause.
- 600 tests passed, 12 ignored; lint and packaging passed. Not run: a long endurance run, and the daily scan.

## 2026-12-23 - Compact index and parallel scan

- Replaced full paths and the three-letter index with distinct names and a folder tree (ADR 0010). One million synthetic entries went from 316 MB to 62 MB.
- Three real drives, 11.16 million entries: 580 MB. Most searches took less than 0.2 s, a regular expression over everything 2 to 3 s, one changed file 32 ms.
- A rare term is slower than before in a small index: about 30 ms instead of 0.1 ms per million entries.
- An existing test found a wrong order for roots that write the drive letter differently. Fixed.
- Reading folders on four threads cut the first scan of all three drives from 240 s to 140 s, with another copy of FFinder running.
- Not run: long endurance run, spinning disks, the daily scan.
- Published 0.4.4. The update from an installed 0.4.3 and the window with the full index are not checked yet.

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
