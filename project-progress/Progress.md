---
session_id: 01a02184-ac95-7312-b22b-8dc15b525ae9
handoff: clean
project: FFinder
progress_schema_version: 1
status: in_progress
path: D:/depot/FFinder
agent_last_used: Claude Code
updated: 2026-09-22
last_milestone: Recorded a small live baseline and fixed folder path and median defects
deployed: false
deployment_url:
sensitivity: normal
commit_progress: true
---

# FFinder

> 2026-07-26: `next-iteration` worktree created from the unified-app-shell baseline. The approved roadmap is recorded in `docs/superpowers/plans/2026-07-26-next-iteration.md`; Task 1 clean-VM evidence remains externally gated, and implementation begins with independent lifecycle recovery work.

> 2026-07-26: Tasks 2 and 3 are complete and review-approved (`0598206`, `e1a16d4`, `b8c7678`, `2f6419d`). Folder-root Settings uses only existing negotiated IPC requests with action gating and strict response/id correlation; GUI regressions cover disconnected refresh and mismatched replies. Focused suites and `scripts/verify-rust.ps1` passed. Next: Task 4 persisted user-facing preferences; clean-VM evidence remains blocked on an elevated guest session.

> 2026-07-30: All branch work is consolidated on `main`. `main` was fast-forwarded to `next-iteration` (46 commits, no merge commit needed) and pushed to `origin/main` (`74073ce..2dc76d3`). `CLAUDE.md` repository guidance was added as `2dc76d3`. Full `scripts/verify-rust.ps1` is green at that head. All feature worktrees and merged local branches were pruned; `main` is the only branch and the only worktree. Development now proceeds directly from `main`. Note: the clean-VM smoke that was previously listed as a merge gate is now a release gate — the merge happened ahead of it at the user's direction.

> 2026-07-30: Task 1 (clean-VM evidence) is postponed at the user's direction; it stays a release gate. Task 4 was found already delivered by `4a1b74e` with only its plan checkboxes unticked. Task 5 (actionable tray/HUD service-state UX) is complete on `main`: a two-layer model separates connection-scoped states from per-root advisories, so one offline root no longer reads as a degraded service. Full `scripts/verify-rust.ps1` green — 424 tests, 0 failures.

> 2026-07-30: Task 6 (keyboard-first HUD actions) is complete on `main`. Result selection lives in `FFinderGuiState` with clamping (no wrap), cleared on a new search and retained across paging; a `GuiShell` trait abstracts the Explorer/clipboard boundary so actions and their error feedback are testable, and the row buttons select-then-activate through the same path as the keyboard. Arrows move, `Enter` opens, `Ctrl+Enter` reveals, `Ctrl+C` copies; activating keys are suppressed while the search box has focus. Reopening the HUD restores caret focus once while results and highlight persist. The sort test caught a real defect — `apply_sort` moved rows while the highlight kept its old index, silently selecting a different file — now the highlight follows the selected path. Full `scripts/verify-rust.ps1` green — 436 tests, 0 failures.

> 2026-07-30: Task 7 (batched watcher changes with safe reconciliation fallback) is complete on `main`. `coalesce_folder_watch_events` collapses a poll into one `RootWatchOutcome` per root — `Targeted` with changes deduplicated by kind and path, or `FullReconcile` with a reason — so a 25-event burst on one path now costs one service request instead of 25. Escalation is strictly per root: overflow, offline/online transitions, ambiguous renames, paths outside the configured root, unknown root ids, and dropped events each force a rescan of that root alone. Reasons reuse the existing watch-event vocabulary, so no second status protocol was added; `ServiceCore::folder_root_paths` was added for path validation. Behavior change worth knowing: an over-limit poll used to return `EventLimitExceeded` and leave affected roots `Fresh`, which claimed freshness the service could not back up after dropping events — it now marks them stale for rescan, while a zero limit remains a configuration error. Startup forced reconciliation and offline-root backoff are unchanged. Full `scripts/verify-rust.ps1` green — 450 tests, 0 failures. Next: Task 8, operational diagnostics and recovery visibility.

## Resume Snapshot

Task 10 remains complete. On 2026-09-22 a portable-service capture was recorded at `artifacts/v1-baseline/2026-09-22/`: deterministic gates passed; startup median 93.56 ms over 3 samples; query `baseline-note` median 98.336 ms over 5 samples; memory peak 8.711 MiB; indexing 109.474 ms for 4 entries; reconciliation 99.064 ms with outcome `stale`. These numbers are one small NTFS observation, not a release threshold.

Two defects found in that capture are fixed and tested. Folder scan paths no longer keep the Windows root separator, and baseline medians use floor division so a 3-sample run keeps the middle value. The capture binary predates the path fix; the artifact does not store search-result paths.

The 2026-08-23 capture remains the no-service evidence: startup and query failed with `service_unavailable`, and indexing was skipped because no probe was supplied. The elevated clean-VM portable/MSI smoke, plus ReFS, network-share, removable-root, and large-folder captures, are still manual release gates.

## Current State

The repository is a Phase 0 Rust workspace and design pack with detailed implementation phase references added. Initial GitHub backup is complete. The first conservative Phase 01 scaffold compiles and is covered by focused tests.

## Last Session

Moved `main` onto the reviewed Task 10 closeout (`c9478a2`), then captured a live portable-service baseline in `artifacts/v1-baseline/2026-09-22/`. Fixed Windows folder-path rendering in `crates/folder-index` and 3-sample median rounding in `scripts/measure-v1-baseline.ps1`. Focused folder-index tests and `scripts/test-v1-baseline.ps1` passed. The portable service was stopped with `ffinder admin shutdown`.

## Current Session Kickoff

2026-08-21: Task 10 kickoff. Approved and committed `docs/superpowers/specs/2026-08-21-task10-quality-baseline-design.md` (`docs: design Task 10 quality baselines`). The design extends the existing baseline script with opt-in startup, query-latency, memory, indexing, and reconciliation observations while retaining deterministic-only compatibility and refusing to infer release gates. Written-spec review is the next checkpoint.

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

The next local code work is done for this pass. Remaining gates need the user: run the elevated clean-VM portable/MSI smoke on `FFinder-SCM-Smoke-20260721` from `docs/24_alpha_release_checklist.md`, and capture ReFS, network-share, removable-root, and large-folder baselines before any performance threshold is accepted.

The 2026-09-22 capture is a 4-entry NTFS observation only. Reconciliation staying `stale` after a forced rebuild is current product behavior, not a missed probe. A low-priority follow-up remains to add host-level external-stop race coverage if a future lifecycle change needs it.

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

No Task 8, Task 9, or Task 10 source-level blocker is open; all are complete. Task 10 no longer has an implementation next step. The low-priority host-level external-stop race coverage follow-up remains non-blocking.

The clean-VM portable/MSI smoke is postponed by user direction as of 2026-07-30 and also remains blocked on an elevated guest session. It is a release gate, not a merge or iteration gate. No source-level blocker is open; `main` is green under full `scripts/verify-rust.ps1`.

The controller shell is not elevated, so the remaining clean-VM release smoke and any elevated live NTFS/manual-matrix capture need the user's elevated PowerShell when required. Successful service-backed startup/query and explicit workload-probe indexing/reconciliation observations remain manual follow-ups, not Task 10 blockers.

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

Open this repository, read `project-progress/Progress.md`, then continue from the next action above. The primary checkout is `main` at `6270cc4`; preserve the existing `D:\depot\FFinder\.worktrees\fix-named-pipe-smoke-hang` worktree unless its owner explicitly requests cleanup.
