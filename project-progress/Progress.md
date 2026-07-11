---
project: FFinder
progress_schema_version: 1
status: in_progress
path: D:/depot/FFinder
agent_last_used: Codex
updated: 2026-07-11
last_milestone: Phase branch merged and verified on main
deployed: false
deployment_url:
sensitivity: normal
commit_progress: true
---

# FFinder

## Resume Snapshot

The completed implementation branch `phase00-01-foundation-usn-scaffold` was fast-forwarded into `main` and pushed to `origin/main` at `2f624a8`. Fresh validation before integration passed `scripts/test-v1-baseline.ps1`, `scripts/test-release-packaging.ps1`, `rtk cargo fmt --all`, `rtk git diff --check`, focused CLI named-pipe/automation tests, and full `scripts/verify-rust.ps1`. The first combined validation command exceeded the command budget while packaging plus the full verifier ran in one shell, but the isolated full verifier and all component checks passed. Continue new work only from an isolated branch based on `main`.

The live V1 baseline capture path is repaired and one named-hardware evidence run is recorded, pushed as `e7d3600`. `scripts/measure-v1-baseline.ps1` now pins the same rustup-resolved `RUSTC`/`RUSTDOC` paths as `verify-rust.ps1`, defaults to an isolated `target/v1-baseline-msvc` Cargo directory, and preserves inline Markdown code literals. RED evidence: the baseline script test caught missing toolchain pins, missing target isolation, and malformed inline-code output. GREEN/final verification: the focused script test passed after each repair; the live capture on ASUS ROG Strix G713QM / Ryzen 9 5900HX / 64 GiB completed with all four deterministic V1 regression gates passing; `rtk cargo fmt --all` and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed. This is evidence only, not a wall-clock or memory release gate.

Remaining-work remediation now has a tested, fail-closed folder runtime startup policy in `ffinder-service-host`, pushed as `ee2773a`. `FolderRuntimeStartupMode` defaults to `Disabled`; `InjectedTickOnly` continues to represent caller-owned bounded test/dev hooks; and `Autonomous` requires configured roots plus a nonblocking watcher, rejecting the synchronous Windows watcher adapter. This records the dedicated future folder-runtime phase as the automatic-start gate without changing foreground or SCM service runtime behavior. RED evidence: `folder_runtime_policy` failed first on missing planner types/functions and then on the missing nonblocking-watcher guard. GREEN/final verification: the focused policy test passed 6 tests; the full `ffinder-service-host` suite passed with one manual elevated SCM smoke ignored; focused clippy, `rtk cargo fmt --all`, `rtk git diff --check`, and `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed.

Remaining-work remediation local evidence scaffolds are implemented and verified. Added `scripts/measure-v1-baseline.ps1` plus `scripts/test-v1-baseline.ps1` for named-hardware V1 baseline capture, with RED evidence from the test failing on the missing script and GREEN/final evidence from the focused script test passing. Added `docs/34_v1_baseline_results.md`, ReFS manual smoke checklist updates, proposed ADR 0004 for shell integration security, security/decision-log references, and `docs/superpowers/plans/v2-capability-promotion-template.md`. Verification passed: focused baseline script test, `rtk cargo fmt --all`, `rtk git diff --check`, and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`. Remaining open work is now intentionally manual/elevated, hardware-dependent, post-smoke service hardening, MSI-deferred by user direction, real-alpha-issue follow-up, or explicit V2 runtime promotion.

Remaining-work remediation Track 3 service-host runtime hosting is implemented and verified. `ffinder-service-host` now depends on `ffinder-daemon`, exposes `FolderRuntimeTickLimits`, `FolderRuntimeTickReport`, and `run_folder_runtime_tick`, and has `run_service_host_request_count_with_folder_runtime` for bounded named-pipe request serving that runs injected watcher and reconciliation scheduler ticks through the same `ServiceCore` IPC request path before serving each request. RED evidence: focused `ffinder-service-host --test folder_runtime_hosting` failed on missing runtime tick APIs, and focused `--test serve service_host_runs_folder_runtime_tick_before_serving_request` failed on missing service-host loop integration. GREEN/final verification passed: focused folder runtime hosting tests passed 2 tests, focused service-host named-pipe runtime test passed, combined focused service-host runtime tests passed 4 tests, full `ffinder-service-host` tests passed with the manual SCM smoke ignored, focused service-host clippy passed after cleanup, `rtk cargo fmt --all` passed, `rtk git diff --check` passed, and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed. This does not yet auto-create the synchronous Windows watcher adapter in long-running service mode; nonblocking/autonomous service policy and live network/removable validation remain manual/future work.

Remaining-work remediation Track 1 Task 1.1 is implemented and verified. Added `crates/ffinder-service-host` as a workspace crate with `ServiceHostConfig`, `ServiceHostConfigError`, `default_folder_root_config_path()`, and the `ffinder-service-host` binary entry point. The config parser supports `--pipe`, `--folder-root-config`, and `--request-limit`; validates project-owned `ffinder-*` pipe segments through `ffinder-ipc`; defaults the folder-root config path under `FFinder/folder-roots.ffroots`; and keeps runtime hosting, SCM lifecycle, packaging, watcher/scheduler hosting, MSI polish, and V2 runtime promotion out of this slice. RED evidence: focused `ffinder-service-host --test config` failed on missing config APIs. GREEN/final verification passed: focused config tests passed 3 tests, focused service-host clippy passed, `rtk cargo fmt --all` passed, `rtk git diff --check` passed, and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed. Next implementable step is Track 1 Task 1.2, the bounded named-pipe service loop over the persisted folder-root config path.

Remaining-work remediation Track 1 Task 1.2 is implemented and verified. `ffinder-service-host` now exposes `run_service_host_once`, `run_service_host_request_count`, and `ServiceHostReport`, builds `ServiceCore::with_folder_root_config_file` over the configured persisted folder-root config path, serves bounded named-pipe requests through the existing IPC transport, and the binary now runs that bounded loop using `--request-limit` or effectively unbounded default service behavior. RED evidence: focused `ffinder-service-host --test serve` failed on missing `run_service_host_request_count`. GREEN/final verification passed: focused named-pipe serve test passed 1 test, full `ffinder-service-host` tests passed 4 tests, focused service-host clippy passed, `rtk cargo fmt --all` passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Next implementable step is Track 1 Task 1.3, packaging `ffinder-service-host.exe` in portable release artifacts with honest non-installed service metadata.

Remaining-work remediation Track 1 Task 1.3 is implemented and verified. Portable release packaging now builds and includes `bin/ffinder-service-host.exe`, release metadata records `service-host=included` and `service-installer=not-included`, and user/admin/known-limitations docs distinguish explicit foreground service-host testing from installed Windows service lifecycle. RED evidence: `scripts/test-release-packaging.ps1` failed because metadata did not label the service host as included. GREEN/final verification passed: packaging test passed, real `package-release.ps1 -NoMsi` build into a temp output directory produced ZIP/checksums/metadata, `rtk cargo fmt --all` passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. MSI workflow polish remains deferred; next implementable step is Track 2.1, the pure Windows service lifecycle planning model.

Remaining-work remediation Track 2 Task 2.1 is implemented and verified. `ffinder-service-host` now has `ServiceLifecycleAction`, `ServiceLifecyclePlan`, `ServiceLifecycleError`, and `plan_service_lifecycle_action` for pure install/start/stop/uninstall planning around the packaged service-host executable and persisted config path. The model validates absolute executable/config paths and does not touch the filesystem or Windows Service Control Manager. RED evidence: focused `ffinder-service-host --test lifecycle_plan` failed on missing lifecycle APIs. GREEN/final verification passed: focused lifecycle tests passed 4 tests, full `ffinder-service-host` tests passed 8 tests, focused service-host clippy passed, `rtk cargo fmt --all` passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Next implementable step is Track 2.2, a Windows-only SCM adapter behind a safe boundary.

Remaining-work remediation Track 2 Task 2.2 is implemented and verified. `ffinder-service-host` now exposes `ServiceManager`, `WindowsServiceManager`, and `ServiceManagerError`, with pure tests for service binary path construction, lifecycle action validation, and Win32 operation/code error mapping. The Windows-only adapter calls documented SCM APIs behind a private FFI module, keeps raw handles private with RAII close behavior, and leaves live install/uninstall smoke ignored/manual because it requires elevation and mutates machine state. Added ADR 0002 for the SCM unsafe boundary and linked it from the unsafe policy and decision log. RED evidence: focused `ffinder-service-host --test scm_adapter` failed on missing adapter APIs. GREEN/final verification passed: focused SCM adapter tests passed 3 tests with 1 ignored live smoke, full `ffinder-service-host` tests passed 11 tests with 1 ignored, focused service-host clippy passed, `rtk cargo fmt --all` passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Next implementable step is Track 2.3, a manual SCM smoke checklist.

Remaining-work remediation Track 2 Task 2.3 is documented and verified. `docs/24_alpha_release_checklist.md` now includes elevated SCM adapter smoke commands, artifact expectations for `bin/ffinder-service-host.exe`, and exact future `sc.exe query/start/stop/delete` commands. `docs/23_troubleshooting.md` now covers SCM smoke failures and cleanup. While documenting the checklist, the current service executable was identified as a foreground service host rather than a true Windows service entry point; start/stop/reboot-start claims remain blocked until that entry point reports service status to SCM. `docs/33_remaining_work.md` now tracks that specific prerequisite instead of a vague lifecycle gap. Verification passed with `rtk git diff --check` and full `scripts/verify-rust.ps1`.

Remaining-work remediation Track 2 service entrypoint mitigation is implemented and verified. `ffinder-service-host` now accepts `--windows-service`, SCM install command construction registers that service mode, and Windows service runtime code enters `StartServiceCtrlDispatcherW`, registers a control handler, reports pending/running/stopped status, and runs the existing IPC service-host loop. RED evidence: focused `ffinder-service-host` tests failed on missing `windows_service()` and missing `WindowsServiceRuntimeState`/status mapping APIs. GREEN/final verification passed: focused service-host tests passed 14 tests with 1 ignored live smoke, focused service-host clippy passed, `rtk cargo fmt --all` passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Elevated live SCM start/stop was not run in this shell; remaining work is to run the clean-machine SCM smoke checklist and then harden graceful stop/cancellation if live evidence shows it is needed.

Remaining-work remediation Track 3.1 first slice is implemented and verified. `ffinder-daemon` now exposes a deterministic `FolderWatcherRuntime` boundary, `FolderWatcherEvent`, bounded `FolderWatcherPollLimits`, `FolderWatcherPollReport`, and `dispatch_folder_watcher_poll_once`, with a scripted fake runtime test proving watcher events dispatch through `ServiceCore` as `FolderRootWatchEvent` requests and oversized polls fail without mutating service state. RED evidence: focused `ffinder-daemon --test folder_watch_runtime` failed on missing watcher runtime APIs. GREEN evidence so far: focused folder watcher tests passed 2 tests and focused daemon clippy passed. Remaining Track 3.1 work is live OS watcher adapter and service-host loop hosting; those are not claimed yet.

Remaining-work remediation Track 3.2 first slice is implemented and verified. `ffinder-daemon` now exposes `FolderReconciliationScheduler`, fake-time due-root selection, `FolderReconciliationTickLimits`, reports, and bounded dispatch through existing `ServiceCore` `FolderRootReconcile { force: true }` requests. RED evidence: focused `ffinder-daemon --test folder_reconciliation_scheduler` failed on missing scheduler APIs. GREEN evidence so far: focused scheduler tests passed 3 tests and focused daemon clippy passed. Remaining scheduler work is production service-host loop hosting; no background scheduler thread or MSI integration is claimed.

Remaining-work remediation Track 3.1 Windows watcher adapter boundary is implemented and verified. `ffinder-daemon` now has a safe `FILE_NOTIFY_INFORMATION` parser, `WindowsFolderWatcherConfig`, `WindowsFolderWatcherRuntime`, private `CreateFileW`/`ReadDirectoryChangesW` FFI, private RAII directory handles, and ignored live watcher smoke coverage. Added ADR 0003 and unsafe-policy links for the new boundary. RED evidence: focused `ffinder-daemon --test folder_watch_runtime` failed on missing parser and Windows watcher APIs. GREEN evidence so far: focused watcher runtime tests passed 6 tests with 1 ignored live smoke, the ignored temp-directory live watcher smoke passed when run explicitly, and focused daemon clippy passed after cleanup. Remaining watcher work is service-host loop hosting and manual live network/removable validation.

Phase 08 folder indexing fallback foundation is implemented, verified, committed, and pushed on branch `phase00-01-foundation-usn-scaffold` as `7360c22`. Added `crates/folder-index` with project-owned folder root ids/config, include/exclude rule validation, cancellable recursive scanning, offline/stale/fresh scan reporting, entry limits, and source-tagged `SearchDocument` rows. Search result rows now preserve `SearchResultSource` through `ffinder-query-engine` and the IPC search response codec. IPC now exposes `FolderRoots`, `FolderRootStatus`, and `FolderRootFreshness`; CLI adds `ffinder folders`; GUI settings/diagnostics show folder root state and search results include source identity. Docs added/updated: `docs/20_folder_indexing_fallback.md`, `docs/18_cli_reference.md`, `docs/19_gui_mvp.md`, `docs/implementation-phases/08-folder-indexing-fallback.md`, and `docs/README.md`. Fresh verification passed with focused GUI/folder/IPC/CLI/query tests, `rtk git diff --check`, and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`. Remaining Phase 08 production work includes watcher hosting, persistent root mutation/config, reconciliation, network-share manual checks, and root rebuild workflows.

Phase 08 folder root mutation IPC contracts are implemented, verified, committed, and pushed as `0cf31de`. IPC now has `FolderRootAdd`/`FolderRootRemove`, `FolderRootChanged`/`FolderRootRemoved`, and stable `AlreadyExists`/`NotFound` error codes. `ServiceCore` handles add/remove through in-memory folder-root state only, reports new roots as `stale` with `configured; scan required`, and does not scan, persist, watch, reconcile, or rebuild. CLI adds negotiated `ffinder folders add <id> <path>` and `ffinder folders remove <id>` commands over the same IPC boundary; GUI search error mapping was updated for the new shared error enum. Docs updated: CLI reference, folder fallback reference, Phase 04 IPC protocol, and Phase 08 plan. Verification passed with focused RED/GREEN protocol/service/CLI tests, full `ffinder-ipc`, full CLI automation, affected clippy, GUI package tests, `rtk git diff --check`, and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.

Phase 08 folder-root service config persistence is implemented, verified, committed, and pushed as `4fa7425`. `ServiceCore::with_folder_root_config_file` loads the existing project-owned `ffinder-folder-roots-v1` config text, initializes stale folder-root statuses from it, persists add/remove mutations back to that file, and reloads persisted roots across fresh service-core instances. This keeps the CLI/service boundary authoritative while still not scanning, watching, reconciling, or executing rebuild/rescan workflows. Verification passed with the focused RED/GREEN service-core persistence test, full `ffinder-ipc`, full `ffinder-folder-index`, focused IPC clippy, `rtk git diff --check`, and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.

Phase 08 folder-root rebuild IPC path is implemented and verified as `576b342`. IPC now has `FolderRootRebuild` and `FolderRootRebuilt`; CLI adds negotiated `ffinder folders rebuild <id> --force`; and `ServiceCore` can explicitly scan one configured folder root into the service search generation, replace that root's indexed rows, and return generation/indexed-entry counts. Rebuilt roots deliberately remain `stale` with `recursive scan completed; stale until reconciliation` because watcher hosting and reconciliation are not implemented. Verification passed with focused protocol/service/CLI rebuild tests, full `ffinder-ipc`, full CLI automation, affected clippy, `rtk git diff --check`, and full `scripts/verify-rust.ps1`. Remaining Phase 08 work: watcher hosting, periodic reconciliation, production service-host invocation of the persisted config path, and network-share/removable-drive manual behavior checks.

Phase 08 MVP contracts are complete and pushed through closeout checkpoint `98ddaad`. IPC now has `FolderRootWatchEvent`, `FolderRootWatchEventKind`, `FolderRootReconcile`, and `FolderRootReconciled`; service-core watcher event intake marks roots stale/offline without changing indexed rows; forced reconciliation rescans one configured root, replaces that root's rows, bumps generation, and keeps freshness stale until a production watcher baseline exists. The phase source doc now treats production OS watcher hosting, scheduler hosting, production service-host lifecycle use of the persisted config path, and live network/removable hardware checks as release/service-lifecycle validation rather than Phase 08 MVP contract gaps. Verification passed with focused protocol/service RED/GREEN tests, full `ffinder-ipc`, full CLI automation, affected IPC/CLI clippy, `rtk git diff --check`, and full `scripts/verify-rust.ps1`.

Phase 07 GUI MVP is implemented, verified, committed, and pushed on branch `phase00-01-foundation-usn-scaffold` as `d9d6c87`. The new `crates/ffinder-gui` crate builds `ffinder-gui` with `egui`/`eframe` 0.32.3 and `egui_extras` 0.32.3, selected because they match the workspace Rust 1.85 floor while current 0.35.0 requires Rust 1.92. The GUI is an unprivileged IPC client over the existing named-pipe contract: it negotiates protocol version, loads status/volumes, runs paged searches with cancellation IDs, maps service unavailable/rebuild required/stale/invalid query/permission denied states, and does not bypass service authorization. The eframe shell includes search input, virtualized result table, local name/path sorting, open/open-folder/copy path actions, settings volume surface, diagnostics/status surface, and an explicit local system-wide metadata warning. Current IPC search rows only carry paths, so GUI size/modified/kind columns display `unknown` until a later richer-result contract. Docs added/updated: `docs/19_gui_mvp.md`, `docs/implementation-phases/07-gui-mvp.md`, `docs/07_security_privacy_legal.md`, and `docs/README.md`. Verification passed with focused GUI tests, GUI clippy, GUI package tests, `rtk git diff --check`, and full `scripts/verify-rust.ps1`.

This session continues Phase 02 after pushed checkpoint `dfc724a` with a narrow filesystem-backed last-known-good pointer boundary in `crates/index-store`. `SnapshotStore` now publishes and reads `snapshots/last-known-good` using the same strict `generation=<n>\n` parser as `snapshots/current`, requires the target `generation-<n>` directory to exist, uses the shared safe pointer replacement helper, and reports distinct LKG read/write/replace/parse categories. It remains narrow: no WAL/checkpoint files, mutable replay, automatic fallback policy, daemon/service, live replay, GUI, extra Windows API coupling, serde, third-party dependencies, LKG segment validation, or fsync/durable flush semantics.

Bounded `FSCTL_ENUM_USN_DATA` enumeration is implemented, controller-verified, and pushed as commit `c38478e` on branch `phase00-01-foundation-usn-scaffold`. Commit `7b7d460` added the conservative `ffinder scan <drive-root>` CLI path. Commit `d775558` extends that path with an owned, explicitly bounded repeated enumeration loop over the existing one-batch boundary. Commit `38901ed` infers the full NTFS root file reference from `Ntfs64` batch records when the low 48-bit MFT entry index is `5`. User-provided elevated smoke after that fix succeeded with `records=603`, `paths_resolved=4`, and `paths_unresolved=599`. Commit `ffcc0db` adds explicit `directories=` and `files=` counts from `USN_RECORD.file_attributes`, classifying `FILE_ATTRIBUTE_DIRECTORY` (`0x10`) records as directories and all others as files for this POC.

Phase 02 has started with conservative `crates/core-model` in-memory slices. Commit `aa9104b` added item kind/lifecycle, `ItemMetadata`, `JournalCheckpoint`, `DirtyVolumeState`, `SnapshotSchemaVersion`, `SnapshotGeneration`, and `SnapshotManifest` as project-owned values. Commit `9e4b394` adds `NameTable`, `VolumeTable`, volume-scoped `FileIdentity`, `VolumeRecord`, and `ParentGraph` path reconstruction from `ItemMetadata`. There is no disk serialization, filesystem I/O, raw OS buffer exposure, or Windows API coupling in `crates/core-model`.

Commit `4eedcc7` adds in-memory snapshot layout identity, segment descriptor/manifest entry value types, pure manifest validation, checkpoint durability boundaries, and current/last-known-good recovery decisions in `crates/core-model`. The slice remains pre-I/O: no serde dependency, no file serialization, no manifest pointer, no WAL/checkpoint files, and no filesystem calls.

Commit `534c80f` adds a pure in-memory persistence commit protocol model in `crates/core-model`: staged, pending, current, and last-known-good generation pointers; staged-manifest durability transitions; pending-to-current promotion; checkpoint write eligibility only at or behind the durable manifest generation; and recovery decisions that complete valid pending commits or fall back to current/LKG/rebuild. It remains pre-I/O: no serde dependency, no filesystem calls, no manifest pointer files, no WAL files, and no daemon/service/live replay/GUI.

Commit `1836066` adds serialization format modeling only in `crates/core-model`: snapshot schema/segment format compatibility decisions, deterministic manifest segment ordering, segment payload magic bytes, byte lengths, dependency-free checksums, and pure borrowed-slice payload envelope validation. It remains pre-I/O: no serde dependency, no file serialization implementation, no filesystem calls, no manifest pointer files, no WAL/checkpoint files, and no daemon/service/live replay/GUI.

Commit `d7ea686` continues Phase 02 with dependency-free segment byte encoding/decoding over in-memory buffers only. `crates/core-model` now has an owned `Vec<u8>` encoder and borrowed `&[u8]` parser/validator for a fixed segment header carrying magic, kind, generation, format version, payload length, and checksum. It remains pre-filesystem: no serde dependency, no `std::fs`, no file/open/rename behavior, no manifest pointer, no WAL/checkpoint files, and no daemon/service/live replay/GUI.

Commit `d54f64a` continues Phase 02 with pure in-memory WAL/update-log modeling only. `crates/core-model` now has project-owned update sequence numbers, entry classes/kinds for upsert/tombstone/rename/checkpoint boundaries, per-entry item identity where applicable, checkpoint boundary validation against durable snapshot generation, strict sequence validation, and replay planning from a snapshot generation plus ordered entries. Checkpoint commit `b21d3a8` records and pushes that update-log work. It remains pre-filesystem: no serde dependency, no `std::fs`, no file/open/rename behavior, no manifest pointer, no WAL/checkpoint files on disk, and no daemon/service/live replay/GUI.

Commit `3df2db2` adds dependency-free name-table row content serialization over in-memory buffers only. `crates/core-model` now encodes deterministic name rows as `u32` row count followed by ordered `u32` name id, `u32` UTF-8 byte length, and raw UTF-8 bytes, and decodes them back into a `NameTable` with explicit malformed-row errors. The payload remains suitable for wrapping in the existing segment byte codec and still has no filesystem I/O, serde, manifest pointer, WAL/checkpoint files on disk, daemon/service/live replay/GUI, or Windows API coupling.

Commit `414dd3f` adds dependency-free volume-table row content serialization over in-memory buffers only. `crates/core-model` now encodes deterministic volume rows as `u32` row count followed by ordered row ids, UTF-8 volume key string, UTF-8 root path prefix, and tagged fixed-size root `FileKey` bytes for current `Ntfs64`, `Refs128`, and `FileId128` variants. Decode rebuilds a `VolumeTable` and reports malformed-row errors for short headers, non-sequential volume ids, invalid UTF-8 strings, unknown file-key tags, truncated fixed/variable fields, duplicate volume keys, and trailing bytes. The payload remains suitable for wrapping in the existing segment byte codec and still has no filesystem I/O, serde, manifest pointer, WAL/checkpoint files on disk, daemon/service/live replay/GUI, or Windows API coupling.

Commit `1afb720` adds dependency-free metadata-row segment content serialization over in-memory buffers only. `crates/core-model` now encodes deterministic dense `ItemId` rows from current `ItemMetadata` fields: item id, volume id, file key, optional parent file key, UTF-8 name, kind, size, attributes, and lifecycle. Decode returns owned `ItemMetadata` rows and reports malformed-row errors for short headers, non-sequential item ids, invalid item kind/lifecycle tags, unknown file-key tags, invalid parent presence/tag combinations, truncated file keys/parent keys/names, invalid UTF-8 names, and trailing bytes. It remains pre-filesystem: no serde dependency, no `std::fs`, no file/open/rename behavior, no manifest pointer, no WAL/checkpoint files on disk, and no daemon/service/live replay/GUI.

This session adds pure in-memory snapshot segment set assembly and borrowed validation in `crates/core-model`. The new boundary wraps the existing name, volume, and metadata row payload encoders with `encode_snapshot_segment_bytes`, represents the items segment as an explicit empty placeholder, validates borrowed segment bytes by required kind, generation, and format version, rejects duplicates/missing segments, and decodes owned names, volumes, and metadata rows. It remains pre-filesystem: no serde dependency, no `std::fs`, no file/open/rename behavior, no manifest pointer, no WAL/checkpoint files on disk, and no daemon/service/live replay/GUI.

This session continues Phase 02 after local checkpoint `90257ad` with dependency-free item-row segment content serialization in `crates/core-model`. `ItemRecord` now encodes dense `ItemId` plus `FileIdentity` only, validates dense item ids and duplicate file identities, supports current `FileKey` variants, and is wired into snapshot segment set assembly/decoding. Names, kind, lifecycle, size, attributes, and parentage remain in metadata rows. The slice remains pure in-memory with no serde, `std::fs`, file/open/rename behavior, manifest pointer files, WAL/checkpoint files on disk, daemon/service/live replay/GUI, or Windows API coupling.

This session continues Phase 02 after pushed checkpoint `88fdf19` with pure in-memory manifest-to-segment consistency validation in `crates/core-model`. The new `validate_snapshot_manifest_segments` boundary applies existing manifest validation first, decodes borrowed segment byte buffers with `decode_snapshot_segment_bytes`, matches bytes to manifest entries by `SnapshotSegmentKind`, compares full descriptors, and reports structured manifest, byte decode, missing, duplicate, unexpected, and descriptor mismatch errors. It remains pre-filesystem: no serde dependency, no `std::fs`, no file/open/rename behavior, no manifest pointer files, no WAL/checkpoint files on disk, and no daemon/service/live replay/GUI.

This session continues Phase 02 after pushed checkpoint `93a30c6` with the first filesystem-backed persistence boundary in a new `crates/index-store` crate. `SnapshotStore` validates a `SnapshotManifest` against borrowed encoded segment bytes, validates logical segment names for conservative filesystem safety, writes exact Items/Names/Volumes/Metadata byte buffers to a unique staging directory under `snapshots`, and publishes deterministic `generation-<n>` directories by rename. It remains narrow: no manifest pointer files, WAL/checkpoint files, recovery loading, daemon/service, live replay, GUI, Windows API coupling, serde, or third-party dependencies.

This session continues Phase 02 after pushed checkpoint `cc199aa` with a filesystem-backed current-generation pointer boundary in `crates/index-store`. `SnapshotStore` now publishes and reads a project-owned text pointer at `snapshots/current` using exact format `generation=<n>\n`, requires the target `generation-<n>` directory to exist before publishing, writes through a same-directory temp pointer, and strictly rejects malformed pointer contents with structured parse errors. Commit `9ada082` fixes current-pointer replacement on Windows by using a private `MoveFileExW(MOVEFILE_REPLACE_EXISTING)` helper rather than remove-before-rename. It remains narrow: no WAL/checkpoint files, recovery loading beyond reading the pointer value, service/daemon, live replay, GUI, NTFS/USN API coupling, serde, or fsync/durable flush semantics.

## Current State

The repository is a Phase 0 Rust workspace and design pack with detailed implementation phase references added. Initial GitHub backup is complete. The first conservative Phase 01 scaffold compiles and is covered by focused tests.

## Last Session

Continued Phase 02 with TDD by adding pure item-row segment content serialization and snapshot segment set Items payload wiring in `crates/core-model/src/lib.rs`. Red evidence: focused `ffinder-core-model item_segment` failed with missing `ItemRecord`, item row encode/decode APIs, item row error types, and segment-set item-row wiring. Green/final verification passed locally: focused item-row tests passed with 3 tests, full `ffinder-core-model` passed with 46 unit tests and 0 doctests, `rtk git diff --check` exited 0, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0. Controller verification after commit `c28371c` passed: focused item-row tests passed with 3 tests, full `ffinder-core-model` passed with 46 tests, `rtk git diff --check` exited 0, and full `scripts/verify-rust.ps1` exited 0. Commit `c28371c` is pushed to `origin/phase00-01-foundation-usn-scaffold`.

## Current Session Kickoff

Continuing after pushed Phase 08 checkpoint `7360c22` and progress checkpoint `803c7b4` with Phase 09 packaging, release, and ops. Source of truth is `docs/implementation-phases/09-packaging-release-and-ops.md`. First bounded implementation scope is a repeatable portable release artifact path with checksum/content verification, release workflow scaffolding, release notes/checklist/docs, issue templates, and explicit unsigned/MSI preflight labeling. A real MSI that registers/removes a production service is blocked until a production service executable and installer project exist; this checkpoint will document that rather than implying installer behavior exists.

Continuing after pushed Phase 09 checkpoint `b7d76ec` and progress checkpoint `10abe87` with Phase 10 V1 hardening and power features. Source of truth is `docs/implementation-phases/10-v1-hardening-and-power-features.md`. User explicitly deferred MSI install/upgrade/uninstall workflow polish as a TODO until the broader project is complete. First bounded Phase 10 slice: project-owned local user-profile data for optional search/run history, bookmarks/saved filters, and versioned file-list export/import. Defer ReFS, shell integration, regex mode, content indexing, enterprise ACL-aware mode, and installer polish unless a smaller testable boundary becomes necessary.

Continuing after pushed Phase 07 checkpoint `d9d6c87` and progress checkpoint `64a8a0e` with Phase 08 folder indexing fallback. Source of truth is `docs/implementation-phases/08-folder-indexing-fallback.md`. Initial bounded scope is an end-to-end foundation slice: folder root config/rule/scanner model, cancellable recursive scan over configured roots, source-aware search rows, IPC status exposure for folder roots, and CLI/GUI state surfaces for listing root state. Defer watcher production integration, network-share manual checks, persistent service installation, shell integration, content indexing, and ACL-aware enterprise behavior unless this slice naturally exposes a smaller testable boundary.

Continuing after pushed Phase 10 checkpoint `762894f` and progress checkpoint `4ba3e5d` with Phase 11 V2 advanced and enterprise. Source of truth is `docs/implementation-phases/11-v2-advanced-and-enterprise.md`. First bounded Phase 11 slice: project-owned V2 capability/threat-model/opt-in foundation with tests, covering explicit security-review and opt-in gates before any content extraction, remote API, plugin, or ACL-aware runtime behavior. Do not enable content indexing, remote search, plugin loading, or enterprise ACL correctness claims in this slice.

## Current Session Result

Phase 08 folder root mutation IPC contracts are implemented, verified, committed, and pushed as `0cf31de`. TDD red evidence: focused IPC protocol and service-core tests failed on missing `FolderRootAdd`, `FolderRootRemove`, `FolderRootChanged`, `FolderRootRemoved`, `AlreadyExists`, and `NotFound`; focused CLI fake-service tests failed on the same missing IPC variants. Green/final verification passed: focused protocol mutation test passed 1 test; focused service-core mutation test passed 1 test; focused CLI `folders_` tests passed 3 tests; full `ffinder-ipc` passed 31 tests; full CLI automation passed 26 tests; affected IPC/CLI clippy passed; GUI package tests passed 13 tests after adding exhaustive handling for the new shared error codes; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed. Remaining Phase 08 work: durable service-host config-store integration, watcher hosting, reconciliation, root rebuild/rescan execution, and network-share manual behavior checks.

Phase 08 folder-root service config persistence is implemented, verified, committed, and pushed as `4fa7425`. TDD red evidence: focused `ffinder-ipc --test service_core service_core_persists_folder_root_mutations_to_config_file_without_scanning` failed on missing `ServiceCore::with_folder_root_config_file`. Green/final verification passed: focused persistence test passed 1 test; full `ffinder-ipc` passed 32 tests; full `ffinder-folder-index` passed 9 tests; focused IPC clippy passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed. Remaining Phase 08 work now centers on root rebuild/rescan execution, watcher hosting, periodic reconciliation, and network-share manual behavior checks.

Phase 08 folder-root rebuild IPC path is implemented and verified as `576b342`. TDD red evidence: focused IPC protocol, service-core, and CLI fake-service tests failed on missing `FolderRootRebuild`/`FolderRootRebuilt` variants and CLI command support; the first service green attempt exposed the existing scanner behavior that indexes both directories and files, so the assertion was corrected to the scanner contract. Green/final verification passed: focused protocol rebuild test passed 1 test; focused service-core rebuild test passed 1 test; focused CLI `folders_rebuild_` tests passed 2 tests; full `ffinder-ipc` passed 33 tests; full CLI automation passed 28 tests; affected IPC/CLI clippy passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed. Remaining Phase 08 work now centers on watcher hosting, periodic reconciliation, production service-host invocation of the persisted config path, and network-share/removable-drive manual behavior checks.

Phase 08 folder-root watcher/reconciliation contracts are implemented and verified as `e3c3a64`. TDD red evidence: focused IPC protocol and service-core tests failed on missing `FolderRootWatchEventKind`, `FolderRootWatchEvent`, `FolderRootReconcile`, and `FolderRootReconciled`. Green/final verification passed: focused protocol watch/reconcile test passed 1 test; focused service-core watch/reconcile test passed 1 test; full `ffinder-ipc` passed 35 tests; full CLI automation passed 28 tests; affected IPC/CLI clippy passed; `rtk git diff --check` passed after docs; full `scripts/verify-rust.ps1` passed. Phase 08 MVP contracts are closed; production OS watcher hosting, production reconciliation scheduler hosting, production service-host invocation of the persisted config path, and live network-share/removable-drive checks remain release/service-lifecycle validation work.

Phase 10 user-profile power-feature foundation is implemented, verified, committed, and pushed as `d0393b1`. Added `crates/user-profile` with dependency-free local data models for history settings, optional search/run history, saved filters, bookmarks, and versioned file-list export/import text. TDD red evidence: focused `ffinder-user-profile --test profile_store` first failed on missing `Bookmark`, `SavedFilter`, `UserProfile`, `UserProfileSettings`, `FileListEntry`, and `FileListExport` APIs. Green verification passed: focused `ffinder-user-profile --test profile_store` passed 3 tests; focused `ffinder-user-profile` clippy passed; `rtk git diff --check` passed; full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed. Docs added/updated: `docs/27_v1_power_features.md`, Phase 10 plan, user guide, security model, known limitations, docs index, and README. Persistent GUI/CLI profile workflows remain deferred until a user-visible storage location and UX are defined. MSI install/upgrade/uninstall polish remains a deferred TODO by user decision.

Phase 10 local profile CLI slice is implemented, verified, committed, and pushed as `07ad44f`. Added explicit local `ffinder profile show`, `profile record-search`, `profile add-filter`, `profile add-bookmark`, `file-list export`, and `file-list import` commands over the project-owned profile/file-list text formats. The commands use caller-provided files and do not contact IPC or bypass service authorization. TDD red evidence: focused `ffinder-cli --test automation_cli` failed with usage exit `2` for missing `profile` and `file-list` commands. Green verification passed: focused CLI automation tests passed 17 tests, focused user-profile tests passed 3 tests, focused CLI clippy passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Docs updated: CLI reference, user guide, security model, known limitations, and V1 power-feature foundation.

Phase 10 GUI profile slice is implemented, verified, committed, and pushed as `5a126c8`. Added `ffinder-gui` dependency on `ffinder-user-profile`, GUI state support for explicit profile paths, loading saved filters/bookmarks from project-owned profile text, saving the current search as a named filter, and saving named bookmark paths. The Settings view now exposes local profile file controls and saved filter/bookmark lists. These controls operate on caller-provided local files and do not send IPC requests. TDD red evidence: focused `ffinder-gui --test gui_state` failed on missing profile state APIs. Green verification passed: focused GUI state tests passed 13 tests, focused GUI clippy passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Docs updated: GUI reference, user guide, security model, known limitations, and V1 power-feature foundation.

Phase 10 diagnostics collect slice is implemented, verified, committed, and pushed as `03e9585`. Added service-backed `ffinder diagnostics collect` over existing IPC contracts: negotiate once, request `Status`, request `FolderRoots`, and render combined human/JSON/CSV diagnostics for service health, generation, volume freshness/dirty reasons, folder-root freshness/details, and client SID. TDD red evidence: focused `ffinder-cli --test automation_cli diagnostics_collect_json_combines_status_and_folder_root_state` failed with usage exit `2` before the command existed. Green verification passed: focused diagnostics test passed, full CLI automation passed 18 tests, focused CLI clippy passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Docs updated: CLI reference, user guide, troubleshooting guide, and V1 power-feature foundation.

Phase 10 minimal diagnostics bundle slice is implemented, verified, committed, and pushed as `4047d87`. Added service-backed `ffinder diagnostics bundle <output-dir>` over existing IPC contracts: negotiate once, request `Status`, request `FolderRoots`, write `FFINDER-DIAGNOSTICS.txt`, and write `service-state.json` using the same JSON snapshot as `diagnostics collect`. The bundle explicitly excludes search results, logs, local profile data, telemetry, repair behavior, and service authorization bypass. TDD red evidence: focused `ffinder-cli --test automation_cli diagnostics_bundle_writes_minimal_support_files_without_private_data` failed with usage exit `2` before the command existed. Green verification passed: focused bundle test passed, full CLI automation passed 19 tests, focused CLI clippy passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Docs updated: CLI reference, user guide, troubleshooting guide, known limitations, and V1 power-feature foundation.

Phase 10 default profile path policy slice is implemented, verified, committed, and pushed as `1bc5a73`. Added `ffinder-user-profile::default_profile_path`, which maps a local app data root to `FFinder\profile.ffprofile` and rejects an empty root. Added local no-IPC `ffinder profile default-path [--local-app-data <dir>] [--output human|json|csv]`, which reports `%LOCALAPPDATA%\FFinder\profile.ffprofile` without creating, reading, or writing profile data. TDD red evidence: focused `ffinder-user-profile --test profile_store default_profile_path_uses_local_app_data_project_directory` failed on missing path APIs; focused `ffinder-cli --test automation_cli profile_default_path_reports_local_app_data_policy_without_ipc` failed with usage exit `2` before the CLI command existed. Green verification passed: user-profile profile-store tests passed 4 tests, CLI automation passed 20 tests, focused clippy passed for both touched crates, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Docs updated: CLI reference, user guide, security model, known limitations, docs index, and V1 power-feature foundation.

Phase 10 deterministic query regression gate slice is implemented, verified, committed, and pushed as `4f6b04c`. Added `evaluate_query_with_metrics`, `QueryEvaluationMetrics`, `benchmark_synthetic_corpus_with_budget`, and `v1_query_benchmark_reports` in `ffinder-query-engine`. The first V1 gate uses stable operation-count budgets for the existing synthetic corpora: small 16/16, medium 256/256, and large 4096/4096 evaluated documents for `file ext:txt type:file`; it intentionally does not claim wall-clock latency or memory budgets yet. TDD red evidence: focused `ffinder-query-engine --test evaluator v1_query_benchmark_reports_enforce_deterministic_operation_budgets` failed on missing `v1_query_benchmark_reports`. Green verification passed: focused query-engine package tests passed, focused query-engine clippy passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Docs added/updated: `docs/28_v1_performance_regression.md`, Phase 03 benchmark baseline, Phase 10 plan, docs index, and known limitations.

Phase 10 alpha issue triage scaffold is implemented, verified, committed, and pushed as `7395fbf`. Added `crates/alpha-triage` with local `AlphaIssue`, category/severity parsing, `AlphaTriageReport`, category counts, high-priority counts, and a V1 blocker rule for high-priority correctness/performance/packaging issues. Added local no-IPC `ffinder alpha-triage summarize --issue <id> <category> <severity> <title> ... [--output human|json|csv]`. TDD red evidence: focused `ffinder-alpha-triage --test triage` failed on missing alpha triage APIs; focused CLI automation failed with usage exit `2` before the command existed. Green verification passed: focused alpha-triage tests, full CLI automation, focused clippy for `ffinder-alpha-triage` and `ffinder-cli`, `rtk git diff --check`, and full `scripts/verify-rust.ps1`. Docs added/updated: `docs/29_alpha_issue_triage.md`, CLI reference, user guide, V1 power-feature foundation, Phase 10 plan, docs index, and known limitations. Remote issue ingestion and automatic regression-test generation remain deferred.

Phase 10 bounded regex query mode is implemented, verified, committed, and pushed as `3cbc534`. Added `regex` dependency to `ffinder-query-engine`, `QueryPredicate::Regex`, a 128-byte pattern cap, parse-time regex syntax validation, quoted `regex:"..."` support, case-insensitive normalized name/path matching, per-evaluation regex compilation caching, cancellation coverage through the existing evaluator checks, and `v1_regex_benchmark_reports`. TDD red evidence: focused parser/evaluator tests failed on missing `QueryPredicate::regex` and `v1_regex_benchmark_reports`. Green verification passed: focused query-engine tests, focused query-engine clippy, `rtk git diff --check`, and full `scripts/verify-rust.ps1`. Docs added/updated: `docs/30_bounded_regex_mode.md`, CLI reference, user guide, known limitations, V1 power features, V1 performance regression gates, Phase 10 plan, and docs index. Regex remains filename/path metadata only, with operation-count gates but no wall-clock or memory budget claims.

Phase 10 ReFS capability classifier is implemented, verified, committed, and pushed as `b50173d`. Added `FilesystemKind`, `UsnFileIdentityKind`, and `UsnVolumeCandidate` in `ffinder-winfs-usn` to classify fixed NTFS volumes with `FILE_SUPPORTS_USN_JOURNAL` as `Ntfs64`, fixed ReFS volumes with the same documented flag as `Refs128`, and reject ReFS without USN support before journal work. TDD red evidence: focused `ffinder-winfs-usn --test drive_discovery fixed_ntfs_and_refs_roots_report_usn_identity_capabilities` failed on missing capability types/APIs. Green verification passed: focused winfs drive discovery tests, focused winfs clippy, `rtk git diff --check`, and full `scripts/verify-rust.ps1`. Docs added/updated: `docs/31_refs_capability_hardening.md`, Phase 01 Windows API sequence, Phase 10 plan, known limitations, V1 power-feature foundation, and docs index. Live ReFS enumeration and manual ReFS smoke verification remain deferred.

Phase 10 explicit diagnostics log bundle slice is implemented, verified, committed, and pushed as `dfba5ed`. Added `ffinder diagnostics bundle <output-dir> --include-log <log-file>` for caller-provided local log files only. Included logs are copied under `logs/`, sanitized by basename, capped at 1 MiB per file, and recorded as `log_file` rows in `FFINDER-DIAGNOSTICS.txt`; bundles still include no search results, profile data, automatic log discovery, telemetry, or repair behavior. TDD red evidence: focused CLI automation failed with usage exit `2` before `--include-log` existed. Green verification passed: diagnostics bundle focused tests, full CLI automation, focused CLI clippy, `rtk git diff --check`, and full `scripts/verify-rust.ps1`. Docs updated: CLI reference, user guide, troubleshooting guide, known limitations, V1 power features, and Phase 10 plan.

Phase 10 read-only diagnostics repair-plan slice is implemented, verified, committed, and pushed as `5d61200`. Added service-backed `ffinder diagnostics repair-plan [--output human|json|csv]` over existing IPC contracts: negotiate once, request `Status`, request `FolderRoots`, and render recommended actions for rebuild-required/dirty volumes and stale/offline folder roots. The command is explicitly read-only and does not send rebuild, scan, repair, or mutation IPC requests. TDD red evidence: focused CLI automation failed with usage exit `2` before `diagnostics repair-plan` existed. Green verification passed: focused repair-plan test, full CLI automation passed 23 tests, focused CLI clippy passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Docs updated: CLI reference, user guide, troubleshooting guide, known limitations, V1 power features, and Phase 10 plan.

Phase 10 deterministic V1 regression gate is implemented, verified, committed, and pushed as `762894f`. Added `crates/v1-regression` with a local `run_v1_regression_suite()` report that combines deterministic query operation-count budgets, bounded-regex operation-count budgets, user-profile schema roundtrip, and file-list schema roundtrip. Added local no-IPC `ffinder v1-regression check [--output human|json|csv]`. TDD red evidence: focused `ffinder-v1-regression` test failed on missing `run_v1_regression_suite`; focused CLI automation failed with usage exit `2` before `v1-regression` existed. Green verification passed: `ffinder-v1-regression` tests passed 2 tests, full CLI automation passed 24 tests, focused clippy for `ffinder-v1-regression` and `ffinder-cli` passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Phase 10 is now implemented with documented deferrals for live ReFS smoke, shell integration/security review, measured hardware latency/memory baselines, real alpha issue-specific regression follow-up, mutating repair workflows, and MSI install/upgrade/uninstall polish.

Phase 11 advanced capability gate foundation is implemented, verified, committed, and pushed as `2dc03dc`. Added `crates/v2-advanced` with default-disabled `AdvancedCapability` gates, `ThreatModelStatus`, explicit opt-in/security-review gate evaluation, stable blocker reasons, and draft advanced property/content/hash namespaces separate from the V1 filename/path core. TDD red evidence: focused `ffinder-v2-advanced` failed on missing `AdvancedCapability`, `ThreatModelStatus`, `CapabilityGateInput`, `CapabilityGateDecision`, `AdvancedIndexSchema`, and `v2_capability_gates`. Green verification passed: focused `ffinder-v2-advanced` tests passed 3 tests, focused clippy passed, `rtk git diff --check` passed, and full `scripts/verify-rust.ps1` passed. Docs added/updated: `docs/32_v2_advanced_foundation.md`, Phase 11 plan, security guidance, docs index, and README. Runtime content indexing, remote APIs, plugin loading, duplicate hashing, and ACL-aware correctness claims remain deferred.

Phase 11 sandboxed extractor worker policy model is implemented, verified, committed, and pushed as `3dc0be2`. Added default `ExtractorWorkerPolicy` and `ExtractorRequest`/`ExtractorRequestDecision` modeling in `crates/v2-advanced` for out-of-process-only extraction, a 16 MiB file cap, 2,000 ms timeout, 128 MiB memory limit, archive depth 0, and an allowlist for `txt`, `md`, and `log`. TDD red evidence: focused `ffinder-v2-advanced --test extractor_policy` failed on missing extractor policy/request/decision APIs. Green verification passed: focused extractor policy tests passed 3 tests; full `ffinder-v2-advanced` package tests passed 6 tests; focused clippy passed; `rtk git diff --check` passed; and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed. This remains a model-only policy: no extractor runtime is launched, no content indexing is enabled, and no service authorization path is bypassed.

Phase 11 extraction queue model is implemented, verified, committed, and pushed as `4e2265d`. Added `ExtractionQueue`, `ExtractionQueueConfig`, `ExtractionTaskId`, queue decisions, and cancellation decisions in `crates/v2-advanced`. The model covers bounded queued capacity, bounded in-flight dispatch, `queue_full` backpressure, queued cancellation, running cancellation requests, failure isolation, and capacity release after completion/failure without spawning any worker process. TDD red evidence: focused `ffinder-v2-advanced --test extraction_queue` failed on missing extraction queue APIs. Green verification passed: focused queue tests passed 4 tests; full `ffinder-v2-advanced` package tests passed 10 tests; focused clippy passed; `rtk git diff --check` passed; and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed.

Phase 11 duplicate hashing queue model is implemented, verified, committed, and pushed as `76d467d`. Added `HashQueue`, `HashQueueConfig`, `HashCandidate`, `HashDigest`, and `HashTaskId` in `crates/v2-advanced`. The model covers file-size rejection, queued-byte budget rejection, dispatch byte-budget throttling, in-flight worker limits, queued/running cancellation, failure isolation, and duplicate grouping from supplied completed digests without opening files or hashing content. TDD red evidence: focused `ffinder-v2-advanced --test hashing_queue` failed on missing hash queue APIs. Green verification passed: focused hashing queue tests passed 4 tests; full `ffinder-v2-advanced` package tests passed 14 tests; focused clippy passed; `rtk git diff --check` passed; and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed.

Phase 11 local API policy model is implemented, verified, committed, and pushed as `be4e218`. Added `LocalApiPolicy`, `LocalApiRequest`, and `LocalApiRequestDecision` in `crates/v2-advanced`. The model requires loopback-only binding, rejects remote binds, requires authentication, enforces a 1 MiB request-size limit, enforces a 60 requests/minute limit, and never starts an HTTP server. TDD red evidence: focused `ffinder-v2-advanced --test local_api_policy` failed on missing local API policy APIs. Green verification passed: focused local API policy tests passed 3 tests; full `ffinder-v2-advanced` package tests passed 17 tests; focused clippy passed; `rtk git diff --check` passed; and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed.

Phase 11 plugin SDK policy model is implemented, verified, committed, and pushed as `d1d54e3`. Added `PluginPolicy`, `PluginManifest`, `PluginCapability`, and `PluginPolicyDecision` in `crates/v2-advanced`. The model keeps plugins disabled by default, supports SDK version 1 only for prototypes, requires signatures and manifest review, allows only read-only search-result/diagnostics capabilities, rejects mutating or remote-network capabilities, and never loads plugin code. TDD red evidence: focused `ffinder-v2-advanced --test plugin_policy` failed on missing plugin policy APIs. Green verification passed: focused plugin policy tests passed 3 tests; full `ffinder-v2-advanced` package tests passed 20 tests; focused clippy passed; `rtk git diff --check` passed; and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed.

Phase 11 ACL-aware prototype policy model is implemented, verified, committed, and pushed as `1c7311f`. Added `AclPolicy`, `AclIdentity`, `AclSnapshot`, `AclAuthorizationRequest`, and `AclAuthorizationDecision` in `crates/v2-advanced`. The model is prototype-only, fail-closed, and operates only over caller-supplied ACL snapshots: explicit allow permits, explicit deny rejects, unknown identity rejects, and missing ACL state rejects. It does not read OS ACLs or claim ACL-aware correctness. TDD red evidence: focused `ffinder-v2-advanced --test acl_policy` failed on missing ACL policy APIs. Green verification passed: focused ACL policy tests passed 3 tests; full `ffinder-v2-advanced` package tests passed 23 tests; focused clippy passed; `rtk git diff --check` passed; and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed.

Phase 11 advanced-index migration planning model is implemented, verified, committed, and pushed as `83602fb`. Added `AdvancedIndexSchemaVersion`, `AdvancedIndexMigrationPlanner`, and `AdvancedIndexMigrationPlan` in `crates/v2-advanced`. The model uses the existing advanced index when current and target schema versions match, plans known contiguous migration steps, and requires rebuild for missing migration steps, opt-in changes, downgrades, or invalid steps. It does not read indexes, write indexes, execute migrations, or publish rebuilt generations. TDD red evidence: focused `ffinder-v2-advanced --test advanced_migration` failed on missing migration planner APIs. Green verification passed: focused migration tests passed 3 tests; full `ffinder-v2-advanced` package tests passed 26 tests; focused clippy passed; `rtk git diff --check` passed; and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed.

Phase 11 admin policy surface model is implemented, verified, committed, and pushed as `4f6d100`. Added `AdminPolicyInput`, `AdvancedAdminPolicySurface`, and `AdminPolicyEntry` in `crates/v2-advanced`. The model summarizes existing capability gates from per-capability opt-in state, reports blocked/prototype-allowed capabilities and stable blocker reasons, and never enables runtime behavior. TDD red evidence: focused `ffinder-v2-advanced --test admin_policy` failed on missing admin policy APIs. Green verification passed: focused admin policy tests passed 2 tests; full `ffinder-v2-advanced` package tests passed 28 tests; focused clippy passed; `rtk git diff --check` passed; and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed.

Phase 11 is complete as a prototype/model foundation. The implemented boundaries cover capability gates, admin policy summaries, advanced index namespaces, extractor worker policy, extraction queue state, duplicate hashing queue state, local API policy, plugin SDK policy, ACL prototype authorization, and advanced-index migration planning. Runtime content extraction, HTTP/remote API exposure, plugin loading, runtime hashing, OS ACL evaluation, migration execution, rebuilt-generation publication, and ACL-aware correctness claims remain explicit future-phase deferrals.

Phase 08 folder root config store model is implemented, verified, committed, and pushed as `62f3698`. Added `FolderRootConfigStore` and `FolderConfigStoreError` in `crates/folder-index` with dependency-free `ffinder-folder-roots-v1` text roundtrip, duplicate root-id rejection without mutation, remove/list semantics, and malformed-record rejection. This is a persistence model for future root mutation surfaces; it does not wire CLI/service IPC add/remove commands, watcher hosting, reconciliation, or rebuild workflows. TDD red evidence: focused `ffinder-folder-index --test config_store` failed on missing config-store APIs. Green verification passed: focused config-store tests passed 4 tests; full `ffinder-folder-index` package tests passed 9 tests; focused clippy passed; `rtk git diff --check` passed; and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed.

Phase 09 portable release packaging is implemented, verified, committed, and pushed as `b7d76ec`. Added `scripts/test-release-packaging.ps1` with TDD red evidence against the missing package script, then added `scripts/package-release.ps1` to build/copy CLI and GUI release binaries into `FFinder-<version>-windows-x64.zip`, include license/notice/security/docs, write `RELEASE-METADATA.txt`, and generate `SHA256SUMS.txt`. Added GitHub release workflow scaffolding, CI packaging test coverage, issue templates for bugs and release smoke, release notes template, user/admin/troubleshooting/security/known-limitations docs, alpha checklist, and README/contribution/release-distribution updates. Verification passed: packaging test, real local package build `scripts/package-release.ps1 -Version 0.4.0-preview -NoMsi`, `rtk git diff --check`, and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`. Full MSI install/upgrade/uninstall acceptance remains blocked until a production Windows service executable and installer project exist.

Phase 08 folder fallback foundation is implemented, verified, and pushed as `7360c22`. TDD coverage added source-aware search rows in `ffinder-query-engine` and `ffinder-ipc`; folder root id/config/rule/scanner behavior in new crate `crates/folder-index`; IPC folder root listing; CLI `folders` output and source-tagged search JSON/CSV; and GUI fake-IPC state for folder roots plus source display. Docs now describe folder fallback behavior, rule limits, stale/offline states, CLI listing, GUI surfaces, and deferred watcher/persistent mutation work. Verification passed: focused `ffinder-query-engine --test evaluator`, `ffinder-ipc --test protocol`, `ffinder-ipc --test service_core`, `ffinder-folder-index`, `ffinder-cli --test automation_cli`, `ffinder-gui --test gui_state`; `rtk git diff --check`; and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.

Phase 07 GUI MVP is implemented and locally verified. Added `crates/ffinder-gui` with an `egui`/`eframe` binary and a toolkit-independent GUI state/view-model boundary. The GUI remains an unprivileged IPC client over the existing Phase 06 named-pipe contracts, with fake-IPC tests for status loading, service unavailable, rebuild required, stale/dirty freshness, search rows, invalid query, permission denied, cancellation, sorting, and the system-wide metadata warning. The app shell includes search input, paged/virtualized result table, local name/path sorting, open/open-folder/copy actions, settings volume surface, diagnostics/status surface, and explicit metadata warning. Added `docs/19_gui_mvp.md`, updated Phase 07 docs, docs index, and security guidance. Verification passed: focused GUI red/green tests, `rtk cargo clippy -p ffinder-gui --all-targets -- -D warnings`, `rtk cargo test -p ffinder-gui`, `rtk git diff --check`, and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.

Phase 06 CLI and automation is implemented and verified. Added path-bearing search result rows in `ffinder-query-engine` and `ffinder-ipc`; added IPC protocol coverage for search rows, rebuild request/response, and permission-denied errors; added CLI `status`, `volumes`, `search`, and `rebuild` commands over a testable IPC client abstraction while preserving `scan`; added stable output modes, exit codes, daemon-not-running handling, CSV/path/JSON rendering, timeout cancellation request behavior, fake-service tests, and a Windows named-pipe dev-server smoke test. Added `docs/superpowers/plans/2026-07-04-phase06-cli-and-automation.md` and `docs/18_cli_reference.md`. Verification: focused `ffinder-ipc` and `ffinder-cli` package tests passed; `rtk git diff --check` exited 0; full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.

Implemented, verified, and pushed a pure injectable replay cycle in `crates/core-model` as commit `9162553`. RED evidence: focused `ffinder-core-model phase05_replay_cycle` failed on missing `run_journal_replay_cycle` and `JournalReplayCycleOutcome`. GREEN/final verification: focused `ffinder-core-model phase05_replay_cycle` passed 3 tests; `cargo fmt --all -- --check` exited 0; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.

Continued Phase 05 with persisted replay publication in `crates/index-store`, pushed as `847aa56`. Added `SnapshotStore::publish_replayed_current_snapshot_generation`, which decodes the loaded current snapshot segment set, applies a `JournalReplayBatch` through `MutableSnapshotModel`, writes the replayed generation as current, and publishes the replay checkpoint only after the durable generation exists. Up-to-date replay reuses the existing generation path and publishes only the checkpoint. RED evidence: focused `ffinder-index-store phase05_persisted_replay_publishes_generation_before_checkpoint` failed on missing `publish_replayed_current_snapshot_generation`; focused `phase05_persisted_replay_up_to_date_publishes_checkpoint_without_rewriting_generation` failed with `GenerationAlreadyExists` before the no-op branch was restored. GREEN/final verification: focused `ffinder-index-store phase05_persisted_replay` passed 2 tests; full `ffinder-index-store` passed 61 tests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.

Continued Phase 05 with dirty replay outcome publication in `crates/index-store`, pushed as `39044ec`. Added `SnapshotStore::publish_dirty_volume_state_from_replay_outcome`, which persists dirty-volume state only for `JournalReplayCycleOutcome::Dirty` and leaves applied/up-to-date outcomes as dirty-state no-ops. RED evidence: focused `ffinder-index-store phase05_dirty_replay_outcome` failed on missing `publish_dirty_volume_state_from_replay_outcome`. GREEN/final verification: focused dirty and non-dirty replay outcome tests passed; full `ffinder-index-store` passed 63 tests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.

Continued Phase 05 with new `crates/daemon` orchestration, pushed as `c02a2d5`. Added `LiveReplayVolume`, `run_live_replay_tick`, `run_live_replay_loop`, bounded loop limits/reporting, service-state freshness updates, dirty-state publication on journal mismatch, replayed generation publication on applied journal batches, and `fetch_replay_batch_from_usn_journal` over the safe `winfs-usn` bounded journal-read API. RED evidence: focused `ffinder-daemon` failed on missing live replay APIs; focused adapter test failed on missing `fetch_replay_batch_from_usn_journal`. GREEN/final verification: focused `ffinder-daemon` passed 5 tests covering dirty status, applied replay, bounded high-change loop, zero-limit rejection, and safe USN read adapter; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.

## Next Action

Use `docs/33_remaining_work.md` and `docs/superpowers/plans/2026-07-06-remaining-work-remediation.md` as the active remediation plan. `main` now contains the completed implementation. Create an isolated continuation branch from `main`, then select only work whose explicit prerequisite is already met. The elevated clean-machine SCM smoke remains the next lifecycle validation; graceful active-IPC cancellation follows its evidence. The nonblocking watcher implementation, live network/removable checks, ReFS/hardware evidence, MSI workflow, shell runtime, and V2 runtime capabilities remain explicitly gated.

## Remaining Work

Remaining work is tracked in `docs/33_remaining_work.md`, with the execution sequence in `docs/superpowers/plans/2026-07-06-remaining-work-remediation.md`. Major buckets are release/service lifecycle, folder fallback runtime validation, V1 hardening, V2 runtime promotion, and manual checks not covered by automated verification.

Phase 10 user-profile foundation, default profile path policy, explicit local CLI profile/file-list commands, explicit GUI profile-file controls, read-only CLI diagnostics collection, read-only repair-plan output, diagnostics bundle with explicit log inclusion, deterministic V1 regression gates, local alpha issue triage scaffolding, bounded regex filename/path query mode, and ReFS USN capability classification are verified and pushed. Phase 10 is implemented with documented deferrals for live ReFS smoke, shell integration/security review, measured hardware latency/memory baselines, real alpha issue-specific regression follow-up, mutating repair workflows, and MSI install/upgrade/uninstall polish.

Phase 11 is complete as a verified model/prototype foundation. Future V2 work remains intentionally deferred: runtime content extraction, HTTP/remote APIs, plugin loading, runtime duplicate hashing, real OS ACL evaluation, migration execution, rebuilt-generation publication, and release claims for ACL-aware correctness.

Phase 08 now has verified folder root config, mutation, persistence, explicit rebuild, watcher-event intake, and forced reconciliation IPC paths. Remaining release-validation work includes production OS watcher hosting, production reconciliation scheduler hosting, production service-host use of the persisted folder-root config path, and live network-share/removable-drive checks.

## Done

- [x] Initialized project progress tracking.
- [x] Added the implementation phase document set.
- [x] Linked the new index from the existing docs index and high-level roadmap.
- [x] Ran the required `rg` verification commands.
- [x] Updated project progress and Obsidian notes with verification results.
- [x] Ran baseline checks before backup.
- [x] Created initial backup commit `3f925cd`.
- [x] Pushed `main` to `origin`.
- [x] Verified remote branch exists.
- [x] Created feature branch `phase00-01-foundation-usn-scaffold` for the next implementation pass.
- [x] Recorded Phase 00 governance checks in `docs/implementation-phases/00-foundation-governance-check-2026-06-30.md`.
- [x] Added `scripts/verify-rust.ps1` to pin rustup stable `RUSTC`, `RUSTDOC`, and `CARGO_TARGET_DIR`.
- [x] Added safe `crates/winfs-usn` USN_RECORD_V2 parser and parent/name path reconstruction scaffold.
- [x] Verified the workspace with `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.
- [x] Reviewed the bounded pass with a separate `gpt-5.5 high` review agent.
- [x] Reran verification in the controller session before commit.
- [x] Committed the bounded pass as `854d75f`.
- [x] Pushed branch `phase00-01-foundation-usn-scaffold` to origin.
- [x] Researched official Microsoft filesystem API pages for the Phase 01 Windows boundary.
- [x] Added ADR 0001 for the Windows filesystem API boundary.
- [x] Added the Phase 01 Windows API sequence design note.
- [x] Updated the research map, open questions, decision log, phase docs, project progress, and Obsidian notes.
- [x] Verified documentation references with `rg` scans.
- [x] Verified the Rust workspace with `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.
- [x] Controller reran blocker-resolution verification before commit.
- [x] Added neutral `FILE_ID_128` file-key support in `crates/core-model`.
- [x] Added safe `USN_RECORD_V3` parser support in `crates/winfs-usn`.
- [x] Added parser tests for valid V3 records, V3 minor-version parsing, filename bounds, odd filename length, and invalid UTF-16.
- [x] Updated parser-version docs, project progress, and Obsidian notes.
- [x] Verified V3 support with focused red/green tests, `rtk git diff --check`, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.
- [x] Controller reran clean focused tests and full verification.
- [x] Committed and pushed the V3 parser slice as `7b41223`.
- [x] Added safe drive-letter root discovery and filesystem detection APIs in `crates/winfs-usn`.
- [x] Kept unsafe/FFI inside the documented Windows-only boundary and returned owned project values.
- [x] Added focused unit tests and an ignored Windows smoke test for drive discovery.
- [x] Verified with focused tests, the ignored smoke test, `rtk git diff --check`, crate-only forbidden-symbol scan, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.
- [x] Controller reran focused discovery tests and full Rust verification.
- [x] Committed and pushed the discovery/filesystem boundary as `5f877c4`.
- [x] Add read-only volume handle path/open boundary with RAII close.
- [x] Add `FSCTL_QUERY_USN_JOURNAL` metadata query into owned project values.
- [x] Add focused pure tests and ignored/manual Windows smoke test.
- [x] Verify no `FSCTL_ENUM_USN_DATA` implementation was added.
- [x] Run final Rust verification and commit without pushing.
- [x] Controller reran focused journal tests and full Rust verification.
- [x] Pushed read-only journal-query boundary as `4734168`.
- [x] Add `FSCTL_ENUM_USN_DATA` record enumeration boundary.
- [x] Add pure tests for walking synthetic enumeration response buffers.
- [x] Verify focused enumeration tests fail before implementation.
- [x] Implement owned enumeration options, batch output, and error mapping.
- [x] Add ignored/manual Windows smoke test for a bounded enumeration batch.
- [x] Run focused green `ffinder-winfs-usn` tests.
- [x] Run final `rtk git diff --check` and `scripts/verify-rust.ps1`.
- [x] Add a scriptable `ffinder scan <drive-root>` Phase 01 CLI path.
- [x] Add pure CLI tests for parsing, one-batch formatting, path-table handoff, and clear scan errors.
- [x] Wire CLI scan to `DriveRoot -> query filesystem -> open volume handle -> query USN journal -> one bounded enumeration batch`.
- [x] Report path reconstruction counts without printing full reconstructed user paths by default.
- [x] Verify the CLI slice with focused tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused CLI/path/enumeration tests and full Rust verification.
- [x] Pushed CLI/path reconstruction integration as `7b7d460`.
- [x] Added an owned bounded repeated USN enumeration loop over the existing batch API.
- [x] Added pure loop tests for continuation, max-batch stopping, and zero-limit validation.
- [x] Updated `ffinder scan <drive-root>` to use bounded multi-batch Phase 01 reporting.
- [x] Added pure CLI tests for bounded multi-batch output, one-batch mode distinction, and path handoff counts.
- [x] Verified focused CLI/winfs tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused bounded-loop tests and full Rust verification.
- [x] Pushed bounded repeated enumeration loop as `d775558`.
- [x] Fix CLI path handoff root-anchor inference for sequenced NTFS root file references.
- [x] Controller reran focused root-anchor tests and full Rust verification.
- [x] Pushed root-anchor fix as `38901ed`.
- [x] User reran elevated bounded scan after `38901ed`; live NTFS scan returned `records=603`, `paths_resolved=4`, and `paths_unresolved=599`.
- [x] Added explicit `directories=` and `files=` keys to `ffinder scan <drive-root>` output.
- [x] Verified the file/directory count slice with focused CLI/path tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused file/directory count tests and full Rust verification.
- [x] Pushed file/directory count slice as `ffcc0db`.
- [x] Started Phase 02 with project-owned `core-model` value types for item metadata, item kind/lifecycle, dirty-volume state, journal checkpoint identity, and snapshot manifest identity.
- [x] Verified the Phase 02 value-type slice with focused red/green `ffinder-core-model` tests.
- [x] Ran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` for the Phase 02 value-type slice.
- [x] Controller reran focused Phase 02 value-type tests and full Rust verification.
- [x] Pushed Phase 02 value-type slice as `aa9104b`.
- [x] Added Phase 02 in-memory `NameTable`, `VolumeTable`, `FileIdentity`, `VolumeRecord`, and `ParentGraph` path reconstruction in `crates/core-model`.
- [x] Covered deterministic duplicate interning, path reconstruction by `ItemId` and file identity, missing parent/name reporting, and cycle reporting with focused `ffinder-core-model` tests.
- [x] Verified the Phase 02 name/volume graph slice with focused red/green `ffinder-core-model` tests and full workspace verification.
- [x] Controller reran focused name/volume graph tests and full Rust verification.
- [x] Pushed Phase 02 name/volume graph slice as `9e4b394`.
- [x] Added Phase 02 in-memory snapshot layout identity, segment kinds/descriptors, manifest segment entries, and pure manifest validation in `crates/core-model`.
- [x] Added checkpoint durability and current/last-known-good recovery decision modeling without disk I/O.
- [x] Covered required segment presence, duplicate segment rejection, schema mismatch, corrupt manifest metadata, checkpoint generation ordering, and recovery fallback with focused `ffinder-core-model` tests.
- [x] Verified the Phase 02 snapshot segment/recovery slice with focused red/green tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused snapshot/recovery tests and full Rust verification.
- [x] Pushed Phase 02 snapshot segment/recovery slice as `4eedcc7`.
- [x] Added pure in-memory Phase 02 persistence commit protocol modeling for staged, pending, current, and last-known-good generation transitions.
- [x] Added checkpoint write eligibility decisions that require the checkpoint generation to be no newer than the durable manifest generation.
- [x] Added commit recovery decisions for valid pending completion, current fallback, last-known-good fallback, and rebuild when only staged/corrupt candidates remain.
- [x] Verified the commit protocol slice with focused red/green `ffinder-core-model` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused commit protocol tests and full Rust verification.
- [x] Pushed Phase 02 persistence commit protocol model as `534c80f`.
- [x] Added pure Phase 02 serialization format modeling for snapshot schema/segment format compatibility, deterministic segment ordering, segment payload magic, byte lengths, checksums, and borrowed-slice envelope validation.
- [x] Verified the serialization format model slice with focused red/green `ffinder-core-model` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused serialization format tests and full Rust verification.
- [x] Pushed Phase 02 serialization format model as `1836066`.
- [x] Added dependency-free Phase 02 segment byte encoding/decoding over in-memory buffers in `crates/core-model`.
- [x] Covered owned byte roundtrip plus borrowed-slice rejection of short headers, unknown kind codes, zero format versions, truncated payloads, and checksum mismatches.
- [x] Verified the segment byte codec slice with focused red/green `ffinder-core-model` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused segment byte codec tests and full Rust verification.
- [x] Pushed Phase 02 segment byte codec as `d7ea686`.
- [x] Added pure Phase 02 in-memory WAL/update-log modeling in `crates/core-model`.
- [x] Covered sequence numbers, upsert/tombstone/rename/checkpoint boundary entry kinds, item identity association, strict sequence validation, durable snapshot checkpoint boundary gating, and replay planning.
- [x] Verified the update-log model slice with focused red/green `ffinder-core-model` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused update-log model tests and full Rust verification.
- [x] Pushed Phase 02 update-log model as `d54f64a`.
- [x] Added pure Phase 02 in-memory name-table row content serialization in `crates/core-model`.
- [x] Covered deterministic row ordering, decode roundtrip, and malformed row errors.
- [x] Verified the name-row serialization slice with focused red/green `ffinder-core-model` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused name-row serialization tests and full Rust verification.
- [x] Pushed Phase 02 name-row serialization as `3df2db2`.
- [x] Added pure Phase 02 in-memory volume-table row content serialization in `crates/core-model`.
- [x] Covered deterministic row ordering, current `FileKey` variant tags, decode roundtrip, and malformed row errors.
- [x] Verified the volume-row serialization slice with focused red/green `ffinder-core-model` tests, full core-model library tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused volume-row serialization tests and full Rust verification.
- [x] Pushed Phase 02 volume-row serialization as `414dd3f`.
- [x] Added pure Phase 02 in-memory metadata-row content serialization in `crates/core-model`.
- [x] Covered deterministic dense `ItemId` ordering, current `ItemMetadata` fields, file-key and parent-file-key tags, enum tags, malformed row errors, invalid UTF-8, and trailing bytes.
- [x] Verified the metadata-row serialization slice with focused red/green `ffinder-core-model` tests, full core-model library tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused metadata-row serialization tests and full Rust verification.
- [x] Pushed Phase 02 metadata-row serialization as `1afb720`.
- [x] Added pure Phase 02 in-memory snapshot segment set assembly and borrowed validation in `crates/core-model`.
- [x] Covered complete required segment assembly, explicit empty items placeholder validation, required/duplicate segment checks, generation/format mismatches, and row-payload error routing.
- [x] Verified the segment set slice with focused red/green `ffinder-core-model` tests, full core-model library tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused segment-set tests and full Rust verification.
- [x] Pushed Phase 02 in-memory snapshot segment set assembly as `83da3c5`.
- [x] Added pure Phase 02 item-row segment content serialization in `crates/core-model`.
- [x] Covered deterministic dense item-row ordering, current `FileKey` variants, malformed item-row buffers, duplicate file identity validation, and snapshot segment set Items payload wiring.
- [x] Verified the item-row slice with focused red/green `ffinder-core-model` tests, full core-model library tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused item-row tests and full Rust verification.
- [x] Pushed Phase 02 item-row segment serialization as `c28371c`.
- [x] Added pure Phase 02 manifest-to-segment consistency validation in `crates/core-model`.
- [x] Covered existing manifest validation wrapping, borrowed segment byte decode propagation, missing/duplicate segment bytes, and descriptor mismatches by `SnapshotSegmentKind`.
- [x] Verified the manifest-to-segment validation slice with focused red/green `ffinder-core-model` tests, full core-model library tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused manifest validation tests and full Rust verification.
- [x] Pushed Phase 02 manifest-to-segment validation as `d268917`.
- [x] Added `crates/index-store` package `ffinder-index-store` / lib `ffinder_index_store`.
- [x] Added filesystem-backed `SnapshotStore` generation publish boundary over validated borrowed segment bytes.
- [x] Covered exact segment byte writes, unsafe logical name rejection, validation failure propagation without final publish, and existing generation directory rejection.
- [x] Verified with focused red/green `ffinder-index-store` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Controller reran focused index-store tests and full Rust verification.
- [x] Pushed Phase 02 index-store generation publish boundary as `766a8e0`.
- [x] Added filesystem-backed `SnapshotStore` current-generation pointer boundary at `snapshots/current`.
- [x] Covered pointer publish/read, unpublished generation rejection, pointer replacement, strict malformed-content parse errors, and temp pointer cleanup assertions.
- [x] Fixed current-pointer replacement to avoid remove-before-rename on Windows via private `MoveFileExW(MOVEFILE_REPLACE_EXISTING)` FFI.
- [x] Controller reran focused pointer tests, full `ffinder-index-store`, and full Rust verification.
- [x] Pushed Phase 02 current pointer commits `ba8476b` and `9ada082`.
- [x] Added filesystem-backed `SnapshotStore::load_current_snapshot_segments` recovery-loading boundary.
- [x] Covered deterministic loaded-byte order, current pointer/manifest mismatch, missing generation directory, missing segment file, corrupt loaded segment bytes, and unsafe logical names.
- [x] Verified focused RED/GREEN, full `ffinder-index-store`, full Rust verification, and `rtk git diff --check`.
- [x] Controller reran focused load-current tests, full `ffinder-index-store`, and full Rust verification.
- [x] Pushed Phase 02 recovery loading boundary as `5bc3a52`.
- [x] Added filesystem-backed `SnapshotStore` last-known-good generation pointer boundary at `snapshots/last-known-good`.
- [x] Covered LKG pointer publish/read, missing generation rejection with temp cleanup, replacement between existing generations, and malformed pointer parse errors.
- [x] Verified focused RED/GREEN, full `ffinder-index-store`, full Rust verification, and `rtk git diff --check`.
- [x] Controller reran focused LKG pointer tests, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
- [x] Pushed Phase 02 LKG pointer boundary as `58c8f65`.
- [x] Added filesystem-backed `SnapshotStore::load_last_known_good_snapshot_segments`.
- [x] Covered deterministic LKG segment byte loading, LKG pointer/manifest mismatch, missing generation directory, missing segment file, corrupt loaded bytes, and unsafe logical names.
- [x] Verified focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
- [x] Controller reran focused LKG load tests, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
- [x] Pushed Phase 02 LKG segment loading boundary as `1cd0626`.
- [x] Added filesystem-backed update-log WAL append/read boundary at `wal/update-log.ffwal`.
- [x] Covered missing WAL reads, all current entry-kind roundtrips, non-increasing append rejection without byte mutation, malformed headers/payloads, checksum mismatch, invalid UTF-8, unknown entry kinds, and unknown file-key tags.
- [x] Controller reran focused WAL tests, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
- [x] Pushed Phase 02 update-log WAL file boundary as `294712b`.
- [x] Added filesystem-backed checkpoint metadata file boundary at `checkpoints/current.ffchk`.
- [x] Covered missing checkpoint reads, ordered publish/read roundtrip, replacement, generation durability gating without mutation, malformed checkpoint headers/payloads, checksum mismatch, invalid UTF-8, and trailing payload bytes.
- [x] Controller reran focused checkpoint-file tests, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
- [x] Pushed Phase 02 checkpoint file boundary as `fa44cda`.
- [x] Added read-only `SnapshotStore::observe_current_recovery_inputs`.
- [x] Covered current snapshot/no WAL up-to-date observation, matching checkpoint plus WAL apply planning, checkpoint/current durable-generation mismatch, corrupt WAL propagation, and current snapshot load error propagation.
- [x] Verified focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
- [x] Pushed Phase 02 recovery observation boundary as `9cc6a78`.
- [x] Added LKG pointer and checkpoint file replacement crash-order regression tests.
- [x] Added private replacement injection helpers for LKG pointer and checkpoint publish paths.
- [x] Verified focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
- [x] Pushed Phase 02 replacement crash-order regression tests as `4af892f`.
- [x] Added `SnapshotStore::publish_current_snapshot_generation` load/save integration.
- [x] Covered publishing current plus loading exact bytes back and validation failure preserving the old current pointer.
- [x] Verified focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
- [x] Pushed Phase 02 publish-as-current integration as `6794d6f`.
- [x] Added `SnapshotStore::publish_last_known_good_snapshot_generation` load/save integration.
- [x] Covered publishing LKG plus loading exact bytes back and validation failure preserving the old LKG pointer.
- [x] Verified focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
- [x] Pushed Phase 02 publish-as-last-known-good integration as `56f3b46`.
- [x] Added read-only `SnapshotStore::select_recovery_snapshot_segments`.
- [x] Covered current selection, LKG fallback after current corruption, and rebuild when no candidate loads cleanly.
- [x] Verified focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
- [x] Pushed Phase 02 recovery selection as `61744c4`.
- [x] Added pure in-memory `MutableSnapshotModel` replay in `crates/core-model`.
- [x] Covered ordered upsert/rename/tombstone/checkpoint replay and unknown-identity rollback behavior.
- [x] Run final mutable replay diff check and full repo verification.
- [x] Push Phase 02 mutable replay checkpoint as `84c589f`.
- [x] Added filesystem-backed dirty-volume state file boundary in `crates/index-store`.
- [x] Covered missing reads, publish/read with checkpoint, replacement, failed replacement rollback, and malformed dirty-state bytes.
- [x] Verified focused dirty-volume tests, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
- [x] Push Phase 02 dirty-volume persistence checkpoint as `190715c`.
- [x] Added project-owned item metadata timestamps and persisted them through metadata segment rows.
- [x] Added pure snapshot schema migration planning scaffold with fail-closed rebuild decisions.
- [x] Verified focused timestamp/migration tests, full `ffinder-core-model`, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
- [x] Push final Phase 02 completion checkpoint.
- [x] Add Phase 03 MVP grammar document.
- [x] Add `ffinder-query-engine` crate.
- [x] Add parser, quoted field values, normalization, index/evaluator, paging, cancellation, and synthetic corpus tests.
- [x] Verify focused `ffinder-query-engine`, full repo verification, and `rtk git diff --check`.
- [x] Push Phase 03 query engine checkpoint as `d97b9be`.
- [x] Add Phase 04 IPC protocol/service-core contract tests.
- [x] Add `ffinder-ipc` crate with project-owned protocol types and dependency-free codec.
- [x] Add in-process `ServiceCore` over Phase 03 query engine.
- [x] Document the Phase 04 IPC protocol contract.
- [x] Verify focused `ffinder-ipc`, full repo verification, and `rtk git diff --check`.
- [x] Push first Phase 04 IPC/service-core checkpoint as `b1ed0ff`.
- [x] Add Phase 04 named-pipe transport contract and smoke tests.
- [x] Implement owned pipe-name validation and pipe frame codec.
- [x] Implement one-shot Windows named-pipe server/client adapter around `ServiceCore`.
- [x] Document the named-pipe transport boundary and deferred ACL/service-host work.
- [x] Verify named-pipe transport slice with focused `ffinder-ipc`, full repo verification, and `rtk git diff --check`.
- [x] Push named-pipe transport checkpoint as `d277a60`.
- [x] Add Phase 04 named-pipe client SID spoofing regression coverage.
- [x] Implement OS-level named-pipe client SID capture through impersonation/token APIs.
- [x] Document captured identity behavior and remaining ACL/authorization work.
- [x] Verify identity-capture slice with focused `ffinder-ipc`, full repo verification, and `rtk git diff --check`.
- [x] Push named-pipe identity-capture checkpoint as `a208f6d`.
- [x] Added explicit default named-pipe SDDL security descriptor and Windows server-pipe creation wiring.
- [x] Added bounded `NamedPipeDevServer` dev-loop hosting for local tests/debugging.
- [x] Added transport-level Phase 04 coverage for search, version mismatch, cancellation, malformed payloads, and oversized frames.
- [x] Updated Phase 04 IPC/service docs to record implemented and deferred boundaries.
- [x] Verified final Phase 04 IPC foundation with focused `ffinder-ipc`, full repo verification, and diff whitespace.
- [x] Committed final Phase 04 IPC foundation checkpoint as `20c32f1`.
- [x] Pushed final Phase 04 IPC foundation checkpoint `20c32f1` to origin.

## Blockers

No current implementation blocker. The prior separate-agent quota blocker was cleared by the user explicitly allowing local implementation in this controller agent.

The controller shell is not elevated, so future live NTFS smoke still needs the user's elevated PowerShell when required.

This controller session has only healthy NTFS fixed volumes available, so it cannot perform the required ReFS smoke. Clean-machine SCM lifecycle, actual-service-user network share, and removable-drive checks also require their respective target environments.

Plain `cargo test --workspace` remains unreliable on this machine because PATH resolves `C:\ProgramData\chocolatey\bin\cargo.exe` and `rustc.exe` before rustup shims, and Octave's MinGW `gcc.exe` is used for GNU linking. Use `scripts/verify-rust.ps1` for local verification.

## Deployment

Backed up to `https://github.com/AndriiLavrekha/FFinder`.

## Completion Criteria

- [x] Phase 00 checks recorded for current implementation work.
- [x] Rust verification path documented in the repository.
- [x] Bounded Phase 01 scaffold compiles and has tests.
- [x] Fresh fmt, clippy, and test verification recorded.
- [x] Baseline checks complete.
- [x] Initial commit exists locally.
- [x] `main` is pushed to `origin`.
- [x] Remote branch verification succeeds.
- [x] Phase 01 Windows API sequence blocker resolved.
- [x] Unsafe-boundary ADR accepted before Windows API code.
- [x] USN_RECORD_V3 parser support implemented and verified before Windows API code.
- [x] Drive-letter discovery and filesystem detection boundary implemented and verified.
- [x] Read-only volume-handle opening and USN journal query boundary implemented and verified.
- [x] Bounded `FSCTL_ENUM_USN_DATA` enumeration boundary implemented and verified.
- [x] Controller reran focused enumeration tests and full Rust verification.
- [x] Pushed bounded enumeration boundary as `c38478e`.
- [x] CLI/path reconstruction integration over the bounded enumeration API.
- [x] Bounded repeated enumeration loop over the batch API.
- [x] Manual elevated bounded scan smoke verified with representative path resolution above zero.
- [x] File and directory counts reported by the Phase 01 CLI scan.
- [x] Phase 03 query parser/search engine MVP implemented, verified, and pushed as `d97b9be`.
- [x] Phase 04 service and IPC foundation implemented and verified through `ServiceCore`, named-pipe transport, identity capture, explicit pipe security descriptor, bounded dev loop, and stable IPC contracts.
- [x] Phase 05 replay-core checkpoint implemented, verified, and pushed as `688cfb1`.
- [x] Phase 05 persisted replay publication implemented, verified, and pushed as `847aa56`.
- [x] Phase 05 dirty replay outcome publication implemented, verified, and pushed as `39044ec`.
- [x] Phase 05 daemon live replay orchestration implemented, verified, and pushed as `c02a2d5`.

## Resume Instructions

Open this repository, read `project-progress/Progress.md`, then continue from the next action above. Current implementation branch is `phase00-01-foundation-usn-scaffold`.
