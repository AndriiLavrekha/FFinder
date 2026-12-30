# Archive

## Compacted 2026-12-21

### From Progress.md

#### Current Session Kickoff

Continuing after pushed Phase 08 checkpoint `7360c22` and progress checkpoint `803c7b4` with Phase 09 packaging, release, and ops. Source of truth is `docs/implementation-phases/09-packaging-release-and-ops.md`. First bounded implementation scope is a repeatable portable release artifact path with checksum/content verification, release workflow scaffolding, release notes/checklist/docs, issue templates, and explicit unsigned/MSI preflight labeling. A real MSI that registers/removes a production service is blocked until a production service executable and installer project exist; this checkpoint will document that rather than implying installer behavior exists.

Continuing after pushed Phase 09 checkpoint `b7d76ec` and progress checkpoint `10abe87` with Phase 10 V1 hardening and power features. Source of truth is `docs/implementation-phases/10-v1-hardening-and-power-features.md`. User explicitly deferred MSI install/upgrade/uninstall workflow polish as a TODO until the broader project is complete. First bounded Phase 10 slice: project-owned local user-profile data for optional search/run history, bookmarks/saved filters, and versioned file-list export/import. Defer ReFS, shell integration, regex mode, content indexing, enterprise ACL-aware mode, and installer polish unless a smaller testable boundary becomes necessary.

Continuing after pushed Phase 07 checkpoint `d9d6c87` and progress checkpoint `64a8a0e` with Phase 08 folder indexing fallback. Source of truth is `docs/implementation-phases/08-folder-indexing-fallback.md`. Initial bounded scope is an end-to-end foundation slice: folder root config/rule/scanner model, cancellable recursive scan over configured roots, source-aware search rows, IPC status exposure for folder roots, and CLI/GUI state surfaces for listing root state. Defer watcher production integration, network-share manual checks, persistent service installation, shell integration, content indexing, and ACL-aware enterprise behavior unless this slice naturally exposes a smaller testable boundary.

Continuing after pushed Phase 10 checkpoint `762894f` and progress checkpoint `4ba3e5d` with Phase 11 V2 advanced and enterprise. Source of truth is `docs/implementation-phases/11-v2-advanced-and-enterprise.md`. First bounded Phase 11 slice: project-owned V2 capability/threat-model/opt-in foundation with tests, covering explicit security-review and opt-in gates before any content extraction, remote API, plugin, or ACL-aware runtime behavior. Do not enable content indexing, remote search, plugin loading, or enterprise ACL correctness claims in this slice.

#### Current Session Result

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

### From Session Log.md

#### 2026-06-30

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

#### 2026-06-30 Phase 00/01 Kickoff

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

#### 2026-06-30 Phase 01 API Boundary Decision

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

#### 2026-06-30 USN_RECORD_V3 Parser Support

- Read `AGENTS.md`, `project-progress/Progress.md`, and git status before editing; remained on branch `phase00-01-foundation-usn-scaffold` with a clean worktree.
- Started a TDD pass to add safe USN_RECORD_V3 parsing without Windows API calls, FFI, or unsafe Rust.
- Confirmed the active source is Microsoft Learn `USN_RECORD_V3`, which documents `FILE_ID_128` file identifiers, runtime filename offset/length handling, 64-bit buffer alignment, and minor-version compatibility expectations.
- Red evidence: `rtk rustup run stable cargo test --target-dir target/stable-msvc -p ffinder-core-model file_key_supports_ntfs_and_refs_shapes` failed with missing `FileKey::FileId128`; `rtk rustup run stable cargo test --target-dir target/stable-msvc -p ffinder-winfs-usn --test usn_record_parser` failed with missing `UsnRecordVersion::V3` and `FileKey::FileId128`.
- Implemented `FileKey::FileId128([u8; 16])`, `UsnRecordVersion::V3`, and safe V3 parser offsets for `FILE_ID_128`, USN, reason, file attributes, and UTF-16 filename.
- Green evidence: focused parser tests passed (`11 passed`), `rtk git diff --check` exited 0, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0 after fmt, clippy, workspace tests, and doctests.
- Created a local commit with message `Add USN_RECORD_V3 parser support`; branch was not pushed.
- Controller reran clean focused checks for `ffinder-core-model` and `ffinder-winfs-usn` after fixing PowerShell escaping, then reran `scripts/verify-rust.ps1`; all exited 0.
- Pushed commit `7b41223` to `origin/phase00-01-foundation-usn-scaffold`.

#### 2026-06-30 Drive Discovery and Filesystem Detection Slice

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

#### 2026-07-01 Read-Only Journal Query Boundary

- Added read-only volume handle path conversion, `CreateFileW` opening, RAII `CloseHandle`, and `DeviceIoControl(FSCTL_QUERY_USN_JOURNAL)` metadata query.
- Kept raw handles and buffers inside `crates/winfs-usn`; no enumeration control code was added.
- TDD red evidence from the worker: focused `journal_query` test initially failed on unresolved imports/methods/variants for the missing API.
- Controller verification:
  - focused `journal_query` tests passed: 3 passed and 1 ignored manual smoke.
  - `rtk rg -n "FSCTL_ENUM_USN_DATA" crates/winfs-usn` returned no matches.
  - `rtk git diff --check` exited 0.
  - `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Pushed commit `4734168` to `origin/phase00-01-foundation-usn-scaffold`.

#### 2026-06-30 Read-Only Volume Handle and Journal Query Slice

- Read `AGENTS.md`, `project-progress/Progress.md`, RTK guidance, ADR 0001, and `docs/implementation-phases/01-windows-api-sequence.md` before editing.
- Confirmed the active branch is `phase00-01-foundation-usn-scaffold` and the worktree was clean before edits.
- Started a TDD pass for safe `DriveRoot` to `\\.\X:` conversion, read-only `CreateFileW` volume-handle opening, RAII close, and `FSCTL_QUERY_USN_JOURNAL` metadata querying.
- Scope guard: do not implement `FSCTL_ENUM_USN_DATA` or USN record enumeration in this slice.
- Red evidence: `rtk rustup run stable cargo test --target-dir target/journal-red -p ffinder-winfs-usn --test journal_query` failed with unresolved imports/methods/variants for `UsnJournalMetadata`, `open_volume_handle`, `query_usn_journal`, `volume_handle_path`, and journal error variants.
- Implemented an opaque `VolumeHandle`, `VolumeHandlePath`, `UsnJournalMetadata`, read-only `CreateFileW`, RAII `CloseHandle`, and `DeviceIoControl(FSCTL_QUERY_USN_JOURNAL)` conversion to owned metadata.
- Added pure tests for handle path conversion, journal metadata ownership/snapshot boundary, and Win32 error mapping. Added an ignored/manual Windows smoke test for querying the first NTFS candidate.
- Green evidence: focused `ffinder-winfs-usn` tests passed with 25 passed and 2 ignored after using the MSVC-pinned environment.
- Verification passed: `rtk rg -n "FSCTL_ENUM_USN_DATA" crates/winfs-usn` returned no matches, `rtk git diff --check` exited 0, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.

#### 2026-07-01 FSCTL_ENUM_USN_DATA Enumeration Boundary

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

#### 2026-07-01 CLI Path Reconstruction Integration Slice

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

#### 2026-07-01 Bounded Repeated Enumeration Loop Slice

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

#### 2026-07-01 Live Smoke Blocker

- Tried `ffinder scan C:` through the MSVC-pinned cargo path after the bounded loop push.
- The CLI reached the live scan path and returned `status=error` with `open volume handle failed: access denied (Win32 5); administrator/elevation may be required`.
- Confirmed this shell is not elevated: `whoami /groups` reports `BUILTIN\Administrators` as deny-only, and the PowerShell administrator role check returned `False`.
- Blocked next action: rerun the bounded scan from an elevated Windows shell and record the live NTFS result.

#### 2026-07-01 Root Anchor Fix After Elevated Smoke

- User-provided elevated smoke reached live NTFS enumeration: `records=603`, `batches_processed=1`, `has_more_data=false`, but `paths_resolved=0` and `paths_unresolved=603`.
- Added TDD regression for records whose root parent is `FileKey::Ntfs64(0x0001_0000_0000_0005)` rather than bare `5`.
- Fixed CLI path handoff to infer the full NTFS root anchor from `Ntfs64` record or parent keys whose low 48-bit MFT entry index is `5`, preserving the bare-`5` fallback and ignoring 128-bit key variants.
- Controller verification passed after commit `38901ed`: `scan_cli` passed with 6 passed, `path_reconstruction` passed with 4 passed, `rtk git diff --check` exited 0, and `scripts/verify-rust.ps1` exited 0.
- Pushed commit `38901ed` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: rerun elevated `ffinder scan C:` and confirm `paths_resolved` is above zero.

#### 2026-07-01 Elevated Re-Smoke After Root Anchor Fix

- User reran the MSVC-pinned elevated command: `rustup run stable cargo run --target-dir target/stable-msvc -p ffinder-cli -- scan C:\`.
- Live NTFS scan succeeded with `status=ok`, `records=603`, `batches_processed=1`, `has_more_data=false`, and `limit_reached=false`.
- Path handoff improved after `38901ed`: `paths_resolved=4`, `paths_unresolved=599`, satisfying the representative path-resolution smoke check.
- Remaining Phase 01 acceptance gap: scan output reports total `records` but not separate file and directory counts.

#### 2026-07-01 CLI File/Directory Count Slice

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

#### 2026-07-01 Sequenced NTFS Root Anchor Fix

- Started a focused TDD bug fix on branch `phase00-01-foundation-usn-scaffold` after live elevated smoke reported `records=603`, `paths_resolved=0`, and `paths_unresolved=603`.
- Suspected root cause: CLI path handoff anchors `PathTable` at bare `FileKey::Ntfs64(5)`, while live NTFS records can reference the root as a full 64-bit file reference such as `0x0001_0000_0000_0005`.
- Scope remains narrow: fix CLI root-anchor inference/reporting only, preserve scriptable key/value output, do not print full real user paths, and do not widen into daemon/service/persistence/live replay/GUI work.
- Red evidence: after adding `resolves_paths_when_ntfs_root_reference_includes_sequence_number`, the focused CLI test failed because `paths_resolved=2` was absent.
- Implemented CLI-local NTFS root inference: prefer a `FileKey::Ntfs64` record key with low 48-bit MFT entry index `5`, fall back to a parent key with that index, otherwise keep bare `FileKey::Ntfs64(5)`. `FileId128` is not interpreted with NTFS64 rules.
- Green evidence: the focused regression passed; full `scan_cli` passed with 6 tests; `path_reconstruction` passed with 4 tests.
- Final verification: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.

#### 2026-07-01 Phase 02 Core-Model Value Types Kickoff

- Started the first conservative Phase 02 slice on branch `phase00-01-foundation-usn-scaffold`.
- Scope: add project-owned model value types in `crates/core-model` for item metadata, item kind/lifecycle, dirty-volume state, journal checkpoint identity, and snapshot manifest identity.
- Deferred: no disk serialization, filesystem I/O, WAL/checkpoint files, segment formats, manifest publishing, daemon/service/live replay/GUI work, or Windows API coupling in this crate.
- TDD plan: write focused public API tests first, watch them fail for missing types/accessors, then implement minimal owned Rust types to pass.
- Red evidence: focused `ffinder-core-model` failed with missing public types and constructors/accessors for the new model API.
- Implemented `ItemKind`, `ItemLifecycle`, `ItemMetadataInput`, `ItemMetadata`, `JournalCheckpoint`, `DirtyVolumeReason`, `DirtyVolumeState`, `SnapshotSchemaVersion`, `SnapshotGeneration`, and `SnapshotManifest` in `crates/core-model/src/lib.rs`.
- Green evidence: focused `ffinder-core-model` passed with 9 tests under the pinned Rust environment.
- Final verification before closeout: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.

#### 2026-07-01 Phase 02 Name Volume Graph Kickoff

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

#### 2026-07-01 Phase 02 Snapshot Segment Recovery Model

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

#### 2026-07-01 Phase 02 Persistence Commit Protocol Model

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

#### 2026-07-02 Phase 02 Serialization Format Model Kickoff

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

#### 2026-07-02 Phase 02 Segment Byte Codec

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

#### 2026-07-02 Phase 02 WAL Update Log Model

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

#### 2026-07-02 Phase 02 Row Segment Serialization Kickoff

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

#### 2026-07-02 Phase 02 Volume Row Serialization Kickoff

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

#### 2026-07-02 Phase 02 Metadata Row Serialization Kickoff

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

#### 2026-07-02 Phase 02 In-Memory Snapshot Segment Set Kickoff

- Continuing Phase 02 after pushed checkpoint `d90d8bf` on `phase00-01-foundation-usn-scaffold`.
- Scope: pure in-memory snapshot segment set assembly and borrowed validation in `crates/core-model` only.
- Planned TDD: focused failing `ffinder-core-model` tests first for complete segment set assembly, required segment presence, duplicate rejection, generation/format mismatches, explicit empty items placeholder validation, and row-payload decode errors.
- Deferred: no serde dependency, filesystem I/O, `std::fs`, file/open/rename behavior, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, or Windows API coupling.
- Red evidence: focused `ffinder-core-model` failed with missing `encode_snapshot_segment_set`, `decode_snapshot_segment_set`, and `SnapshotSegmentSetDecodeError`.
- Implemented dependency-free in-memory `SnapshotSegmentSet`, owned segment bytes, borrowed decode result, assembly over existing name/volume/metadata row encoders, explicit empty items placeholder, and validation for required/duplicate segments plus generation/format mismatches.
- Green evidence: focused `snapshot_segment_set` tests passed with 3 tests; full `ffinder-core-model --lib` passed with 43 tests.
- Final verification passed: `rtk git diff --check` exited 0 and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Next: future Phase 02 persistence work remains pre-filesystem until explicitly requested.

#### 2026-07-02 Phase 02 Snapshot Segment Set Controller Checkpoint

- Controller reran focused tests after commit `83da3c5`: `ffinder-core-model` passed with 43 tests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `83da3c5` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary; disk I/O remains deferred.

#### 2026-07-02 Phase 02 Item Row Serialization

- Continued Phase 02 after local checkpoint `90257ad` on `phase00-01-foundation-usn-scaffold`.
- Scope: dependency-free item-row segment content serialization over `Vec<u8>` and `&[u8]` only in `crates/core-model`, plus snapshot segment set Items payload wiring.
- Planned TDD: focused failing `ffinder-core-model` tests first for deterministic dense `ItemId` rows containing only `FileIdentity`, malformed decode errors, duplicate identity validation, and segment-set decode exposure.
- Deferred: no serde dependency, filesystem I/O, `std::fs`, file/open/rename behavior, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, or Windows API coupling.
- Red evidence: focused `ffinder-core-model item_segment` failed with missing `ItemRecord`, item row encode/decode APIs, item row error types, and snapshot segment set item-row wiring.
- Implemented `ItemRecord`, deterministic item-row payloads, current `FileKey` variant support, dense id validation, duplicate `FileIdentity` validation, decoded `item_rows()`, and real Items payload assembly/decoding.
- Verification note: first full `scripts/verify-rust.ps1` run failed on clippy `clone_on_copy` in an item-row test assertion; fixed by copying `ItemRecord` values directly.
- Final verification passed: focused item-row tests passed with 3 tests, full `ffinder-core-model` passed with 46 unit tests and 0 doctests, `rtk git diff --check` exited 0, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Next: continue Phase 02 only with another explicit persistence boundary; disk I/O remains deferred.

#### 2026-07-02 Phase 02 Item Row Serialization Controller Checkpoint

- Controller reran focused tests after commit `c28371c`: `ffinder-core-model item_segment` passed with 3 tests and 43 filtered.
- Controller reran full `ffinder-core-model`: 46 unit tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `c28371c` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary; disk I/O remains deferred.

#### 2026-07-02 Phase 02 Manifest-to-Segment Validation

- Continued Phase 02 after pushed checkpoint `88fdf19` on `phase00-01-foundation-usn-scaffold`.
- Scope: dependency-free manifest-to-segment consistency validation over borrowed in-memory segment bytes in `crates/core-model` only.
- Planned TDD: focused failing `ffinder-core-model` tests first for manifest validation wrapping, borrowed byte decode propagation, missing/duplicate segment bytes, and descriptor mismatches.
- Deferred: no serde dependency, filesystem I/O, `std::fs`, file/open/rename behavior, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, or Windows API coupling.
- Red evidence: focused `ffinder-core-model manifest_segment_validation` failed with missing `validate_snapshot_manifest_segments` and `SnapshotManifestSegmentValidationError`.
- Implemented `validate_snapshot_manifest_segments`, `SnapshotManifestSegmentValidationError`, kind-based matching against manifest descriptors, full descriptor mismatch reporting, and structured missing/duplicate/unexpected byte-kind errors.
- Final verification passed: focused manifest-segment tests passed with 4 tests, full `ffinder-core-model` passed with 50 unit tests and 0 doctests, `rtk git diff --check` exited 0, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Next: continue Phase 02 only with another explicit persistence boundary; disk I/O remains deferred.

#### 2026-07-02 Phase 02 Manifest Segment Validation Controller Checkpoint

- Controller reran focused tests after commit `d268917`: `ffinder-core-model manifest_segment_validation` passed with 4 tests and 46 filtered.
- Controller reran full `ffinder-core-model`: 50 unit tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `d268917` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary; disk I/O remains deferred.

#### 2026-07-02 Phase 02 Index-Store Generation Publish

- Continued Phase 02 after pushed checkpoint `d268917` on `phase00-01-foundation-usn-scaffold`.
- Scope: first filesystem-backed persistence boundary in new `crates/index-store`; publish one validated snapshot generation directory only.
- Planned TDD: focused failing `ffinder-index-store` tests first for exact segment byte writes, unsafe logical names, manifest/segment validation failure propagation, and existing final generation rejection.
- Deferred: manifest pointer files, WAL/checkpoint files, recovery loading, daemon/service, live replay, GUI, Windows API coupling, serde, and third-party crates.
- RED evidence: focused `ffinder-index-store` failed with missing `SnapshotStore` and `SnapshotStoreError` after correcting test-helper API usage.
- Implemented `SnapshotStore`, `PublishedSnapshotGeneration`, structured publish errors, conservative logical-name validation, same-parent staging under `snapshots`, exact byte writes by `SnapshotSegmentKind`, and final `generation-<n>` directory rename.
- Verification note: first full `scripts/verify-rust.ps1` run failed on rustfmt formatting in the new crate; fixed with `cargo fmt --all`.
- Final verification passed: focused `ffinder-index-store` passed with 4 tests and 0 doctests, `rtk git diff --check` exited 0, and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Next: continue Phase 02 with another explicit persistence boundary such as manifest pointer files, recovery loading, or disk-backed WAL/checkpoint files.

#### 2026-07-02 Phase 02 Index-Store Publish Controller Checkpoint

- Controller reran focused tests after commit `766a8e0`: `ffinder-index-store` passed with 4 tests and 0 doctests.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `766a8e0` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary such as manifest pointer files, recovery loading, or disk-backed WAL/checkpoint files.

#### 2026-07-02 Phase 02 Index-Store Current Pointer Kickoff

- Continuing Phase 02 after pushed checkpoint `cc199aa` on `phase00-01-foundation-usn-scaffold`.
- Scope: add a narrow filesystem-backed current-generation pointer API to `crates/index-store`.
- Planned TDD: focused failing `ffinder-index-store pointer` tests first for publish/read, unpublished generation rejection, pointer replacement, strict malformed-content parse errors, and temp cleanup on publish failure where practical.
- Chosen pointer location for this slice: `snapshots/current`, alongside deterministic `generation-<n>` directories.
- Deferred: WAL/checkpoint files, recovery loading beyond reading the pointer target, service/daemon, live replay, GUI, Windows API coupling, and fsync/durable flush semantics.

#### 2026-07-02 Phase 02 Index-Store Current Pointer Result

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

#### 2026-07-02 - Phase 02 index-store recovery loading kickoff

Continuing Phase 02 after pushed checkpoint `dcd6d80` on `phase00-01-foundation-usn-scaffold`.

Planned TDD slice: add `SnapshotStore` API to load the current snapshot generation's exact segment files using an already-provided `SnapshotManifest` and expected schema.

Boundary: read `snapshots/current`, require it matches `manifest.generation()`, load exact files from `snapshots/generation-<n>/<logical_name>` in deterministic manifest order, then call `validate_snapshot_manifest_segments` on the owned bytes before returning.

Deferred: WAL/checkpoint files, last-known-good pointer, mutable replay, daemon/service, live replay, GUI, Windows API coupling beyond the existing private current-pointer replacement helper, serde, and third-party dependencies.

> [!warning]
> This slice intentionally loads bytes only; row-payload decode and future last-known-good/WAL recovery remain separate boundaries.

#### 2026-07-02 - Phase 02 index-store recovery loading result

Implemented `SnapshotStore::load_current_snapshot_segments` plus owned `LoadedSnapshotSegments` / `LoadedSnapshotSegment` return types in `crates/index-store`.

RED: focused `ffinder-index-store load_current` failed with missing `load_current_snapshot_segments`, `CurrentGenerationMismatch`, and `SegmentFileRead`.

GREEN/final: focused `load_current` tests passed with 6 tests and 10 filtered; full `ffinder-index-store` passed with 16 unit tests and 0 doctests; `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0; `rtk git diff --check` exited 0.

> [!note]
> The load boundary reads owned segment bytes only and validates them against the provided manifest after disk reads. Last-known-good fallback, WAL/checkpoint recovery, mutable replay, service/daemon, live replay, GUI, and durable flush semantics remain deferred.

#### 2026-07-02 Phase 02 Load Current Snapshot Controller Checkpoint

- Controller reran focused tests after commit `5bc3a52`: `ffinder-index-store load_current` passed with 6 tests and 10 filtered.
- Controller reran full `ffinder-index-store`: 16 tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `5bc3a52` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary such as LKG pointer handling or disk-backed WAL/checkpoint files.

#### 2026-07-02 Phase 02 Index-Store LKG Pointer Kickoff

- Continuing Phase 02 after pushed checkpoint `dfc724a` on `phase00-01-foundation-usn-scaffold`.
- Scope: add a narrow filesystem-backed last-known-good generation pointer API to `crates/index-store`.
- Planned TDD: focused failing `ffinder-index-store last_known_good` tests first for publish/read, missing generation rejection with temp cleanup, pointer replacement between existing generations, and strict malformed-content parse errors.
- Pointer location: `snapshots/last-known-good`; format: `generation=<n>\n`.
- Deferred: WAL/checkpoint files, mutable replay, automatic fallback policy, daemon/service, live replay, GUI, additional Windows API coupling beyond the existing private pointer replacement helper, serde, third-party dependencies, and fsync/durable flush semantics.

> [!warning]
> This slice publishes and reads the LKG pointer only. It does not validate LKG segment bytes or choose fallback based on corruption.

#### 2026-07-02 Phase 02 Index-Store LKG Pointer Result

- Implemented `SnapshotStore::publish_last_known_good_generation_pointer` and `SnapshotStore::read_last_known_good_generation_pointer`.
- LKG pointer format is strict project-owned text: `generation=<n>\n` at `snapshots/last-known-good`.
- Publishing requires the corresponding `snapshots/generation-<n>` directory and uses the same shared safe pointer replacement primitive as the current pointer.
- RED evidence: focused `ffinder-index-store last_known_good` exited 1 with missing LKG pointer APIs and LKG structured error categories.
- GREEN/final verification passed: focused `last_known_good` tests passed with 4 tests and 16 filtered; full `ffinder-index-store` passed with 20 unit tests and 0 doctests; `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0; `rtk git diff --check` exited 0.
- Remaining caveat: WAL/checkpoint files, mutable replay, automatic fallback policy, LKG segment validation, service/daemon, live replay, GUI, and fsync/durable flushing remain deferred.

#### 2026-07-03 Phase 02 LKG Pointer Controller Checkpoint

- Controller reran focused tests after commit `58c8f65`: `ffinder-index-store last_known_good` passed with 4 tests and 16 filtered.
- Controller reran full `ffinder-index-store`: 20 tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `58c8f65` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary such as LKG segment validation/loading or disk-backed WAL/checkpoint files.

#### 2026-07-03 Phase 02 LKG Snapshot Segment Loading Kickoff

- Continuing Phase 02 after pushed checkpoint `58c8f65` on `phase00-01-foundation-usn-scaffold`.
- Scope: add a narrow filesystem-backed `SnapshotStore::load_last_known_good_snapshot_segments` boundary in `crates/index-store`.
- Planned TDD: focused failing `ffinder-index-store load_last_known_good` tests first for deterministic owned-byte load, LKG pointer/manifest mismatch, missing generation directory, missing segment file, corrupt loaded bytes, and unsafe logical names.
- Boundary: read `snapshots/last-known-good`, require it matches `manifest.generation()`, load exact files from `snapshots/generation-<n>/<logical_name>` in deterministic manifest order, then validate with `validate_snapshot_manifest_segments`.
- Deferred: automatic fallback/recovery selection, WAL/checkpoint files, mutable replay, service/daemon, live updates, CLI/GUI, serde/new dependencies, fsync semantics, and extra Windows API coupling.

#### 2026-07-03 Phase 02 LKG Snapshot Segment Loading Result

- Implemented `SnapshotStore::load_last_known_good_snapshot_segments` using the existing owned `LoadedSnapshotSegments` / `LoadedSnapshotSegment` return types.
- The loader reads `snapshots/last-known-good`, rejects pointer/manifest generation mismatch with `LastKnownGoodGenerationMismatch`, loads exact segment files in deterministic manifest order, and validates loaded bytes with `validate_snapshot_manifest_segments`.
- RED evidence: focused `ffinder-index-store load_last_known_good` exited 1 with missing `load_last_known_good_snapshot_segments` and `LastKnownGoodGenerationMismatch`.
- GREEN/final verification passed: focused `load_last_known_good` passed with 6 tests and 20 filtered; full `ffinder-index-store` passed with 26 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Remaining caveat: automatic fallback/recovery selection, WAL/checkpoint files, mutable replay, service/daemon, live updates, CLI/GUI, and durable flush semantics remain deferred.

#### 2026-07-03 Phase 02 LKG Snapshot Segment Loading Controller Checkpoint

- Controller reran focused tests after commit `1cd0626`: `ffinder-index-store load_last_known_good` passed with 6 tests and 20 filtered.
- Controller reran full `ffinder-index-store`: 26 tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `1cd0626` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary such as disk-backed WAL/checkpoint files or a narrow load/save integration point.

#### 2026-07-03 Phase 02 Update-Log WAL Kickoff

- Continuing Phase 02 after pushed checkpoint `1cd0626` on `phase00-01-foundation-usn-scaffold`.
- Scope: add the first narrow disk-backed update-log WAL file boundary in `crates/index-store` at `wal/update-log.ffwal`.
- Planned TDD: focused failing `ffinder-index-store wal` tests first for missing WAL reads, append/read roundtrip of all current update-log kinds, strict sequence rejection without file mutation, malformed header/version/payload rejection, checksum mismatch rejection, and practical invalid UTF-8 / unknown kind/tag rejection.
- Deferred: automatic recovery selection/fallback policy, replay application, checkpoint compaction/truncation, service/daemon, live updates, CLI/GUI, serde/new dependencies, fsync semantics, and extra Windows API coupling.

#### 2026-07-03 Phase 02 Update-Log WAL Result

- Implemented `SnapshotStore::append_update_log_entries` and `SnapshotStore::read_update_log_entries` over `wal/update-log.ffwal`.
- The WAL uses strict dependency-free records with `FFWAL001` magic, version, payload length, checksum, and payload fields for sequence, snapshot generation, entry kind, item identity, rename target, and checkpoint boundary data.
- RED evidence: focused `ffinder-index-store wal` exited 1 with missing WAL APIs and structured decode/validation error variants.
- GREEN/final verification passed: focused `wal` passed with 6 tests and 26 filtered; full `ffinder-index-store` passed with 32 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Remaining caveat: recovery selection/fallback policy, replay application, checkpoint compaction/truncation, service/daemon, live updates, CLI/GUI, serde/new dependencies, and durable flush semantics remain deferred.

#### 2026-07-03 Phase 02 Update-Log WAL Controller Checkpoint

- Controller reran focused tests after commit `294712b`: `ffinder-index-store wal` passed with 6 tests and 26 filtered.
- Controller reran full `ffinder-index-store`: 32 tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `294712b` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary such as a separate checkpoint-file boundary or a narrow WAL loading integration point.

#### 2026-07-03 Phase 02 Checkpoint File Kickoff

- Continuing Phase 02 after pushed checkpoint `294712b` on `phase00-01-foundation-usn-scaffold`.
- Scope: add a narrow disk-backed checkpoint metadata file boundary in `crates/index-store` at `checkpoints/current.ffchk`.
- Planned TDD: focused failing `ffinder-index-store checkpoint_file` tests first for missing file reads, ordered publish/read roundtrip, replacement semantics, durable snapshot gating without mutation, and strict malformed-byte decode errors.
- Deferred: WAL truncation/compaction, replay application, automatic recovery selection/fallback policy, service/daemon, live updates, CLI/GUI, serde/new dependencies, durable flush semantics, and extra Windows API coupling beyond the existing private replacement helper.

#### 2026-07-03 Phase 02 Checkpoint File Result

- Implemented `SnapshotStore::publish_checkpoint_file` and `SnapshotStore::read_checkpoint_file` over `checkpoints/current.ffchk`.
- The checkpoint file uses strict dependency-free bytes: `FFCHK001`, version `1`, payload length, checksum, checkpoint generation, durable snapshot generation, row count, and ordered `JournalCheckpoint` rows.
- Publishing rejects checkpoint generations after the durable snapshot generation before creating directories or writing temp files.
- RED evidence: focused `ffinder-index-store checkpoint_file` exited 1 with missing checkpoint-file APIs and structured decode/durability error variants.
- GREEN/final verification passed: focused `checkpoint_file` passed with 6 tests and 32 filtered; full `ffinder-index-store` passed with 38 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Remaining caveat: WAL truncation/compaction, replay application, automatic recovery selection/fallback policy, service/daemon, live updates, CLI/GUI, serde/new dependencies, and durable flush semantics remain deferred.

#### 2026-07-03 Phase 02 Checkpoint File Controller Checkpoint

- Controller reran focused tests after commit `fa44cda`: `ffinder-index-store checkpoint_file` passed with 6 tests and 32 filtered.
- Controller reran full `ffinder-index-store`: 38 tests passed and 0 doctests failed.
- Controller reran `rtk git diff --check` and `rtk powershell -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`; both exited 0.
- Pushed `fa44cda` to `origin/phase00-01-foundation-usn-scaffold`.
- Next: continue Phase 02 with another explicit persistence boundary such as a narrow WAL/checkpoint load integration point or crash-order test boundary.

#### 2026-07-03 Separate-Agent Usage Limit Blocker

- Attempted to continue with a single `gpt-5.5 high` worker for the next planned read-only recovery observation boundary.
- Worker `019f26e0-bb96-7273-bdb3-66fc4da4d3e0` errored before producing changes because the multi-agent usage limit was reached; reset was reported as July 8, 2026 10:42 PM.
- Controller closed the errored worker; no separate agents remain active.
- Repository remained clean and synced at `4e52824`.
- Next when unblocked: implement `SnapshotStore` recovery input observation in a separate worker, or proceed locally only if the user explicitly lifts the separate-agent-only constraint.

#### 2026-07-03 Phase 02 Recovery Observation Local Override

- User explicitly allowed continuing in the controller agent instead of a separate worker.
- Scope: add a narrow read-only `SnapshotStore::observe_current_recovery_inputs` boundary that loads current snapshot bytes, optional checkpoint metadata, WAL entries, and computes `UpdateLogReplayPlan`.
- RED evidence: focused `ffinder-index-store observe_recovery` exited 1 with missing `observe_current_recovery_inputs` and `CheckpointDurableSnapshotMismatch`.
- Implemented owned `ObservedRecoveryInputs` plus a checkpoint durable/current snapshot mismatch error.
- GREEN/final verification passed: focused `observe_recovery` passed with 5 tests and 38 filtered; full `ffinder-index-store` passed with 43 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Pushed `9cc6a78` to `origin/phase00-01-foundation-usn-scaffold`.
- Remaining caveat: applying WAL entries, mutable replay integration, fallback selection between current/LKG/rebuild, WAL truncation/compaction, service/daemon, live updates, CLI/GUI, and durable flush semantics remain deferred.

#### 2026-07-03 Phase 02 Replacement Crash-Order Regression

- Continued Phase 02 after pushed checkpoint `81850e4` with a narrow replacement crash-order regression boundary in `crates/index-store`.
- Scope: failed replacement of `snapshots/last-known-good` and `checkpoints/current.ffchk` should preserve the previous durable file and remove temp files.
- RED evidence: focused `ffinder-index-store failed_replacement` exited 1 with missing `publish_last_known_good_generation_pointer_with_replacer` and `publish_checkpoint_file_with_replacer`.
- Implemented private replacement-injection helpers for the LKG pointer and checkpoint file publish paths; public APIs delegate through the existing replacement functions.
- GREEN/final verification passed: focused `failed_replacement` passed with 2 tests and 43 filtered; focused `last_known_good_pointer_failed_publish` passed with 1 test and 44 filtered; full `ffinder-index-store` passed with 45 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Pushed `4af892f` to `origin/phase00-01-foundation-usn-scaffold`.
- Remaining caveat: applying WAL entries, mutable replay integration, fallback selection between current/LKG/rebuild, WAL truncation/compaction, service/daemon, live updates, CLI/GUI, and durable flush semantics remain deferred.

#### 2026-07-03 Phase 02 Publish-As-Current Integration

- Continued Phase 02 after pushed checkpoint `edd1b7c` with a narrow load/save integration boundary in `crates/index-store`.
- Scope: publish a validated snapshot generation and advance `snapshots/current` through one API, then load it back through the existing current loader.
- RED evidence: focused `ffinder-index-store publish_current_snapshot_generation` exited 1 with missing `publish_current_snapshot_generation`.
- Implemented `SnapshotStore::publish_current_snapshot_generation` as a thin composition of validated generation publish plus current-pointer publish.
- GREEN/final verification passed: focused `publish_current_snapshot_generation` passed with 2 tests and 45 filtered; full `ffinder-index-store` passed with 47 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Pushed `6794d6f` to `origin/phase00-01-foundation-usn-scaffold`.
- Remaining caveat: recovery fallback selection, replay application, mutable replay integration, WAL truncation/compaction, service/daemon, live updates, CLI/GUI, and durable flush semantics remain deferred.

#### 2026-07-03 Phase 02 Publish-As-Last-Known-Good Integration

- Continued Phase 02 after pushed checkpoint `28392f8` with a narrow LKG load/save integration boundary in `crates/index-store`.
- Scope: publish a validated snapshot generation and advance `snapshots/last-known-good` through one API, then load it back through the existing LKG loader.
- RED evidence: focused `ffinder-index-store publish_last_known_good_snapshot_generation` exited 1 with missing `publish_last_known_good_snapshot_generation`.
- Implemented `SnapshotStore::publish_last_known_good_snapshot_generation` as a thin composition of validated generation publish plus LKG pointer publish.
- GREEN/final verification passed: focused `publish_last_known_good_snapshot_generation` passed with 2 tests and 47 filtered; full `ffinder-index-store` passed with 49 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Pushed `56f3b46` to `origin/phase00-01-foundation-usn-scaffold`.
- Remaining caveat: recovery fallback selection, replay application, mutable replay integration, WAL truncation/compaction, service/daemon, live updates, CLI/GUI, and durable flush semantics remain deferred.

#### 2026-07-03 Phase 02 Recovery Selection

- Continued Phase 02 after pushed checkpoint `6112242` with a read-only snapshot recovery selection boundary in `crates/index-store`.
- Scope: select current when valid, fall back to LKG on current load failure, and return rebuild when no valid snapshot candidate remains.
- RED evidence: focused `ffinder-index-store select_recovery_snapshot` exited 1 with missing `select_recovery_snapshot_segments` and `SnapshotRecoverySelection`.
- Implemented `SnapshotStore::select_recovery_snapshot_segments` plus `SnapshotRecoverySelection`, preserving structured load errors in fallback/rebuild decisions.
- GREEN/final verification passed: focused `select_recovery_snapshot` passed with 3 tests and 49 filtered; full `ffinder-index-store` passed with 52 unit tests and 0 doctests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Pushed `61744c4` to `origin/phase00-01-foundation-usn-scaffold`.
- Remaining caveat: WAL replay application, mutable replay integration, WAL truncation/compaction, service/daemon, live updates, CLI/GUI, and durable flush semantics remain deferred.

#### 2026-07-03 Phase 05 Persisted Replay Publication

- Continued Phase 05 after pushed checkpoint `9162553` with persisted replay publication in `crates/index-store`, pushed as `847aa56`.
- Scope: decode loaded current snapshot segments, apply a `JournalReplayBatch` through `MutableSnapshotModel`, publish the replayed current generation, then publish the replay checkpoint only after the durable generation exists.
- Added an up-to-date path that reuses the existing generation and publishes only the checkpoint instead of rewriting an existing `generation-<n>` directory.
- RED evidence: focused `ffinder-index-store phase05_persisted_replay_publishes_generation_before_checkpoint` failed on missing `publish_replayed_current_snapshot_generation`; focused `phase05_persisted_replay_up_to_date_publishes_checkpoint_without_rewriting_generation` failed with `GenerationAlreadyExists` before the no-op branch was restored.
- GREEN/final verification passed: focused `ffinder-index-store phase05_persisted_replay` passed 2 tests; full `ffinder-index-store` passed 61 tests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Remaining Phase 05 work: dirty-volume state publication from live mismatch handling, service-hosted live journal reader loop, directory descendant path-cache invalidation, and high-change-rate stress tests.

### From Tasks.md

#### Tasks

- [x] Initialize Awesome Progress Tracker files for this repository.
- [x] Create the implementation phase document set under `docs/implementation-phases/`.
- [x] Update cross-references in `docs/README.md` and `docs/05_implementation_roadmap.md`.
- [x] Run required documentation verification commands.
- [x] Record final status in project progress and Obsidian notes.
- [x] Run baseline checks before initial GitHub backup.
- [x] Create initial backup commit.
- [x] Push `main` to `https://github.com/AndriiLavrekha/FFinder`.
- [x] Verify the remote branch exists after push.
- [x] Start the next implementation pass on branch `phase00-01-foundation-usn-scaffold`.
- [x] Execute and record Phase 00 foundation/governance checks.
- [x] Document a project-owned Rust verification path for local PATH ambiguity.
- [x] Add safe Phase 01 NTFS USN scaffold with tests.
- [x] Run and record final verification.
- [x] Commit and push branch `phase00-01-foundation-usn-scaffold`.
- [x] Research official Microsoft API sources for the Phase 01 Windows boundary.
- [x] Document the exact Phase 01 Windows API sequence before adding Windows API calls.
- [x] Add unsafe-boundary ADR before introducing unsafe Rust.
- [x] Add safe USN_RECORD_V3 support to the MVP parser scaffold.
- [x] Verify USN_RECORD_V3 parser support with focused red/green tests.
- [x] Update docs and progress notes for the resolved parser-version decision.
- [x] Push USN_RECORD_V3 parser support to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Add Phase 01 drive-letter discovery APIs in `crates/winfs-usn`.
- [x] Add Phase 01 drive classification and NTFS filesystem detection APIs in `crates/winfs-usn`.
- [x] Keep `CreateFileW`, `DeviceIoControl`, and USN journal query/enumeration out of this slice.
- [x] Verify the discovery/filesystem slice with focused red/green tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Push discovery/filesystem boundary to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Add read-only volume handle and USN journal query boundary.
- [x] Push read-only journal-query boundary to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Add `FSCTL_ENUM_USN_DATA` record enumeration boundary.
- [x] Add pure tests for walking synthetic enumeration response buffers.
- [x] Verify focused enumeration tests fail before implementation.
- [x] Implement owned enumeration options, batch output, and error mapping.
- [x] Add ignored/manual Windows smoke test for a bounded enumeration batch.
- [x] Run focused green `ffinder-winfs-usn` tests.
- [x] Controller rerun focused `usn_enumeration` tests.
- [x] Controller rerun `rtk git diff --check` and `scripts/verify-rust.ps1`.
- [x] Push bounded enumeration boundary to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Add CLI/path reconstruction integration over the bounded enumeration API.
  - [x] Write focused failing `ffinder-cli` tests first.
  - [x] Implement minimal one-batch `scan` CLI path without widening the Windows boundary.
  - [x] Run focused CLI/winfs tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Commit locally.
  - [x] Controller rerun focused CLI/path/enumeration tests and full Rust verification.
  - [x] Push CLI scan path to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Add safely bounded repeated enumeration loop and richer manual smoke reporting if Phase 01 needs a broader scan path.
  - [x] Write focused failing `ffinder-winfs-usn` loop tests first.
  - [x] Implement minimal owned bounded enumeration helper without exposing raw handles or buffers.
  - [x] Write focused failing `ffinder-cli` reporting tests first.
  - [x] Wire `ffinder scan <drive-root>` to the bounded loop and honest limitation reporting.
  - [x] Run focused tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Commit locally.
  - [x] Controller rerun focused bounded-loop tests and full Rust verification.
  - [x] Push bounded loop to `origin/phase00-01-foundation-usn-scaffold`.
  - [x] Run elevated/manual Windows smoke scan from an administrator shell; enumeration succeeded but path resolution returned zero.
  - [x] Fix sequenced NTFS root-anchor inference after live smoke.
  - [x] Controller rerun focused root-anchor tests and full Rust verification.
  - [x] Push root-anchor fix to `origin/phase00-01-foundation-usn-scaffold`.
  - [x] Rerun elevated/manual Windows smoke scan after `38901ed` and confirm path resolution above zero.
- [x] Add explicit file and directory counts to `ffinder scan <drive-root>` output.
  - [x] Write a focused failing CLI test for `directories=` and `files=` from synthetic attributes.
  - [x] Implement minimal CLI report counting without widening the Windows boundary.
  - [x] Run focused CLI/path verification, diff check, and full Rust verification.
  - [x] Controller rerun focused file/directory count tests and full Rust verification.
  - [x] Push file/directory count slice as `ffcc0db`.
- [x] Start Phase 02 core model and persistence planning/implementation.
  - [x] Add project-owned in-memory value types for item metadata, lifecycle, dirty volume state, journal checkpoint identity, and snapshot manifest identity.
  - [x] Controller rerun focused Phase 02 value-type tests and full Rust verification.
  - [x] Push Phase 02 value-type slice as `aa9104b`.
- [x] Add Phase 02 name/volume table and parent graph/path model integration before disk I/O.
  - [x] Add focused failing `core-model` tests for deterministic name and volume interning.
  - [x] Add focused failing `core-model` tests for path reconstruction by `ItemId` and volume-scoped file identity.
  - [x] Add focused failing `core-model` tests for missing parent, missing name, and cycle reporting.
  - [x] Implement minimal in-memory `NameTable`, `VolumeTable`, `FileIdentity`, `VolumeRecord`, and `ParentGraph` APIs.
  - [x] Verify the slice with focused `core-model` tests and full workspace Rust verification.
  - [x] Controller rerun focused name/volume graph tests and full Rust verification.
  - [x] Push Phase 02 name/volume graph slice as `9e4b394`.
- [x] Continue Phase 02 persistence modeling after the in-memory graph slice.
  - [x] Define snapshot layout identity and segment format boundaries as in-memory value types.
  - [x] Add pure manifest validation for required segments, duplicate segments, schema mismatch, and corrupt segment metadata.
  - [x] Define checkpoint/recovery invariants before implementing disk I/O.
  - [x] Verify the slice with focused red/green `ffinder-core-model` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Controller rerun focused snapshot/recovery tests and full Rust verification.
  - [x] Push Phase 02 snapshot segment/recovery slice as `4eedcc7`.
- [x] Continue Phase 02 persistence after the in-memory snapshot/recovery model.
  - [x] Model the persistence commit protocol before adding disk writes.
  - [x] Add pure staged, pending, current, and last-known-good generation transition APIs.
  - [x] Add checkpoint write eligibility decisions gated by durable manifest generation.
  - [x] Add commit recovery decisions for pending completion, current/LKG fallback, and rebuild.
  - [x] Keep actual file serialization, manifest publishing, WAL/checkpoint files, filesystem I/O, daemon/service, live replay, and GUI out of scope.
  - [x] Controller rerun focused commit protocol tests and full Rust verification.
  - [x] Push Phase 02 persistence commit protocol model as `534c80f`.
- [x] Continue Phase 02 only with an explicitly scoped next persistence boundary.
  - [x] Add pure serialization format modeling without disk I/O.
  - [x] Model format magic/version compatibility, deterministic segment ordering, payload byte lengths, checksums, and borrowed-slice envelope validation.
  - [x] Keep disk I/O, manifest pointer files, WAL/checkpoint files, daemon/service, live replay, and GUI deferred until specifically requested.
  - [x] Verify with focused red/green `ffinder-core-model` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Controller rerun focused serialization format tests and full Rust verification.
  - [x] Push Phase 02 serialization format model as `1836066`.
- [x] Continue Phase 02 with dependency-free segment byte encoding/decoding over in-memory buffers.
  - [x] Add focused failing `core-model` tests for owned byte roundtrip and borrowed-slice decode/validation errors.
  - [x] Implement fixed segment header encoding with magic, kind, generation, format version, payload length, and checksum.
  - [x] Keep filesystem I/O, manifest pointer files, WAL/checkpoint files, daemon/service, live replay, and GUI deferred until specifically requested.
  - [x] Verify with focused red/green `ffinder-core-model` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Controller rerun focused segment byte codec tests and full Rust verification.
  - [x] Push Phase 02 segment byte codec as `d7ea686`.
- [x] Continue Phase 02 with pure in-memory WAL/update-log modeling.
  - [x] Add focused failing `core-model` tests for update-log entry kinds, sequence validation, checkpoint boundary gating, and replay planning.
  - [x] Implement dependency-free in-memory update sequence numbers, entries, validation, and replay decisions.
  - [x] Keep filesystem I/O, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, and GUI deferred until specifically requested.
  - [x] Verify with focused red/green `ffinder-core-model` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Controller rerun focused update-log model tests and full Rust verification.
  - [x] Push Phase 02 update-log model as `d54f64a`.
- [x] Continue Phase 02 with the next explicitly scoped persistence boundary.
  - [x] Add row-level name-table segment content serialization over in-memory buffers.
  - [x] Verify focused red/green `ffinder-core-model` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Keep filesystem I/O, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, and GUI deferred until specifically requested.
  - [x] Controller rerun focused name-row serialization tests and full Rust verification.
  - [x] Push Phase 02 name-row serialization as `3df2db2`.
- [x] Continue Phase 02 with volume-row segment content serialization over in-memory buffers.
  - [x] Add focused failing `ffinder-core-model` tests for deterministic volume rows, file-key tags, and malformed buffers.
  - [x] Implement dependency-free `VolumeTable` row encoding/decoding over `Vec<u8>` and `&[u8]`.
  - [x] Keep filesystem I/O, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, and Windows API coupling deferred.
  - [x] Verify with focused red/green `ffinder-core-model` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Controller rerun focused volume-row serialization tests and full Rust verification.
  - [x] Push Phase 02 volume-row serialization as `414dd3f`.
- [x] Continue Phase 02 with metadata-row segment content serialization over in-memory buffers.
  - [x] Add focused failing `ffinder-core-model` tests for deterministic dense `ItemId` rows, current `ItemMetadata` fields, file-key/parent tags, enum tags, malformed buffers, invalid UTF-8, and trailing bytes.
  - [x] Implement dependency-free metadata row encoding/decoding over `Vec<u8>` and `&[u8]`.
  - [x] Keep filesystem I/O, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, and Windows API coupling deferred.
  - [x] Verify with focused red/green `ffinder-core-model` tests, full core-model library tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Controller rerun focused metadata-row serialization tests and full Rust verification.
  - [x] Push Phase 02 metadata-row serialization as `1afb720`.
- [x] Continue Phase 02 with pure in-memory snapshot segment set assembly and validation.
  - [x] Add focused failing `ffinder-core-model` tests for complete segment set assembly, borrowed decode/validation, required kind checks, descriptor mismatches, and row-payload errors.
  - [x] Implement dependency-free APIs that wrap existing row payload encoders with `encode_snapshot_segment_bytes` and decode borrowed segment bytes through existing row decoders.
  - [x] Keep filesystem I/O, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, and Windows API coupling deferred.
  - [x] Verify with focused red/green `ffinder-core-model` tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Commit locally as `83da3c5`.
  - [x] Controller rerun focused segment-set tests and full Rust verification.
  - [x] Push Phase 02 in-memory snapshot segment set assembly to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Continue Phase 02 with item-row segment content serialization over in-memory buffers.
  - [x] Add focused failing `ffinder-core-model` tests for deterministic dense item rows carrying only `FileIdentity`.
  - [x] Implement dependency-free `ItemRecord` encode/decode over `Vec<u8>` and `&[u8]`.
  - [x] Wire snapshot segment set assembly/decoding so Items carries decoded item rows instead of an empty placeholder.
  - [x] Keep filesystem I/O, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, and Windows API coupling deferred.
  - [x] Verify with focused red/green `ffinder-core-model` tests, full core-model tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Commit locally as `c28371c`.
  - [x] Controller rerun focused item-row tests and full Rust verification.
  - [x] Push Phase 02 item-row segment serialization to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Continue Phase 02 with manifest-to-segment consistency validation over borrowed in-memory buffers.
  - [x] Add focused failing `ffinder-core-model` tests for manifest validation wrapping, borrowed byte decode propagation, missing/duplicate segment bytes, and descriptor mismatches.
  - [x] Implement dependency-free `validate_snapshot_manifest_segments` using `SnapshotSegmentKind` identity rather than logical names or paths.
  - [x] Keep serde, filesystem I/O, manifest pointer files, WAL/checkpoint files on disk, daemon/service, live replay, GUI, and Windows API coupling deferred.
  - [x] Verify with focused red/green `ffinder-core-model` tests, full core-model tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Commit locally as `d268917`.
  - [x] Controller rerun focused manifest validation tests and full Rust verification.
  - [x] Push Phase 02 manifest-to-segment validation to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Continue Phase 02 with first filesystem-backed index-store publish boundary.
  - [x] Create `crates/index-store` as package `ffinder-index-store` / lib `ffinder_index_store`.
  - [x] Add focused failing tests for validated segment byte publish, unsafe logical names, manifest/segment validation failures, and existing generation directories.
  - [x] Implement minimal `SnapshotStore` staging and same-parent atomic directory rename without manifest pointer, WAL/checkpoint files, recovery loading, service/daemon, live replay, GUI, or Windows API coupling.
  - [x] Verify with focused RED/GREEN, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
  - [x] Commit locally as `766a8e0`.
  - [x] Controller rerun focused index-store tests and full Rust verification.
  - [x] Push Phase 02 index-store generation publish boundary to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Fix Phase 01 CLI path handoff for live NTFS root references with sequence numbers.
  - [x] Add a failing CLI regression test with parent root `0x0001_0000_0000_0005`.
  - [x] Implement minimal root-anchor inference without applying NTFS64 assumptions to `FileId128`.
  - [x] Run focused CLI/path tests and final Rust verification.
  - [x] Commit locally and push as `38901ed`.
- [x] Add pure tests for volume handle path conversion, journal metadata ownership, and journal Win32 error mapping.
- [x] Add ignored/manual Windows smoke test for querying a likely NTFS candidate.
- [x] Run focused red and green `ffinder-winfs-usn` tests.
- [x] Confirm no `FSCTL_ENUM_USN_DATA` implementation exists under `crates/winfs-usn`.
- [x] Run final repository Rust verification and commit without pushing.
- [x] Continue Phase 02 with index-store current-generation pointer files.
  - [x] Add focused failing `ffinder-index-store` pointer tests before production code.
  - [x] Implement `SnapshotStore` publish/read current-generation pointer APIs using `snapshots/current`.
  - [x] Keep pointer format project-owned text: `generation=<n>\n`.
  - [x] Require target `generation-<n>` directory to exist before publishing a pointer.
  - [x] Reject malformed pointer contents with structured parse errors.
  - [x] Verify with focused RED/GREEN, full crate, full repo, and `rtk git diff --check`.
  - [x] Commit locally as `ba8476b`.
  - [x] Fix current-pointer replacement to avoid remove-before-rename on Windows.
  - [x] Commit replacement fix locally as `9ada082`.
  - [x] Controller rerun focused pointer tests, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
  - [x] Push Phase 02 current-generation pointer commits to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Continue Phase 02 with index-store current snapshot segment loading.
  - [x] Add focused failing `ffinder-index-store load_current` tests before production code.
  - [x] Implement `SnapshotStore::load_current_snapshot_segments` around `snapshots/current` and `generation-<n>` directories.
  - [x] Return owned segment bytes in deterministic manifest order with generation/path metadata.
  - [x] Reuse current pointer parse/read errors and distinguish pointer mismatch, missing generation directory, missing segment/read I/O, unsafe logical name, and manifest/segment validation failures.
  - [x] Keep WAL/checkpoint files, last-known-good pointer handling, mutable replay, daemon/service, live replay, GUI, extra Windows API coupling, serde, and third-party dependencies deferred.
  - [x] Verify with focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
  - [x] Commit locally as `5bc3a52`.
  - [x] Controller rerun focused load-current tests, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
  - [x] Push Phase 02 recovery loading boundary to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Continue Phase 02 with index-store last-known-good generation pointer files.
  - [x] Add focused failing `ffinder-index-store last_known_good` tests before production code.
  - [x] Implement `SnapshotStore` publish/read LKG pointer APIs using `snapshots/last-known-good`.
  - [x] Keep pointer format project-owned text: `generation=<n>\n`.
  - [x] Require target `generation-<n>` directory to exist before publishing an LKG pointer.
  - [x] Reuse the safe same-directory pointer replacement helper path without remove-before-rename on Windows.
  - [x] Reject malformed LKG pointer contents with structured parse/read errors.
  - [x] Keep WAL/checkpoint files, mutable replay, automatic fallback policy, daemon/service, live replay, GUI, extra Windows API coupling, serde, and third-party dependencies deferred.
  - [x] Verify with focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
  - [x] Commit locally as `58c8f65`.
  - [x] Controller rerun focused LKG pointer tests, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
  - [x] Push Phase 02 LKG pointer boundary to `origin/phase00-01-foundation-usn-scaffold`.
  - [x] Continue Phase 02 with a narrow LKG segment loading/validation boundary.
    - [x] Add focused failing `ffinder-index-store load_last_known_good` tests before production code.
    - [x] Implement `SnapshotStore::load_last_known_good_snapshot_segments` around `snapshots/last-known-good`.
    - [x] Return owned segment bytes in deterministic manifest order with generation/path metadata.
    - [x] Distinguish LKG pointer mismatch/read/parse paths from current-pointer load errors.
    - [x] Verify with focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Commit locally as `1cd0626`.
    - [x] Controller rerun focused LKG load tests, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Push Phase 02 LKG segment loading boundary to `origin/phase00-01-foundation-usn-scaffold`.
  - [x] Continue Phase 02 with a narrow disk-backed update-log WAL file boundary.
    - [x] Add focused failing `ffinder-index-store wal` tests before production code.
    - [x] Implement `SnapshotStore` append/read APIs over `wal/update-log.ffwal`.
    - [x] Encode/decode all current update-log entry kinds with strict malformed-byte errors.
    - [x] Validate appended entries plus existing WAL sequence before writing.
    - [x] Verify focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Commit locally as `294712b`.
    - [x] Controller rerun focused WAL tests, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Push Phase 02 update-log WAL file boundary to `origin/phase00-01-foundation-usn-scaffold`.
  - [x] Continue Phase 02 with a separate checkpoint-file boundary.
    - [x] Add focused failing `ffinder-index-store checkpoint_file` tests before production code.
    - [x] Implement `SnapshotStore` publish/read APIs over `checkpoints/current.ffchk`.
    - [x] Encode/decode checkpoint generation, durable snapshot generation, and ordered journal checkpoints with strict malformed-byte errors.
    - [x] Reject checkpoint generations newer than durable snapshot generations before mutating an existing checkpoint file.
    - [x] Verify focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Commit locally as `fa44cda`.
    - [x] Controller rerun focused checkpoint-file tests, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Push Phase 02 checkpoint file boundary to `origin/phase00-01-foundation-usn-scaffold`.
  - [x] Continue Phase 02 with a narrow WAL/checkpoint load integration point or crash-order test boundary.
    - [x] Separate-agent-only blocker superseded when the user explicitly allowed local implementation.
  - [x] Continue Phase 02 locally with a narrow read-only recovery observation boundary.
    - [x] User explicitly lifted the separate-agent-only constraint for this slice.
    - [x] Add focused failing `ffinder-index-store observe_recovery` tests before production code.
    - [x] Implement `SnapshotStore::observe_current_recovery_inputs`.
    - [x] Return owned current snapshot segments, optional checkpoint file, WAL entries, and `UpdateLogReplayPlan`.
    - [x] Reject checkpoint durable snapshot generation mismatch without choosing fallback policy.
    - [x] Verify focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Commit and push recovery input observation boundary as `9cc6a78`.
  - [x] Continue Phase 02 with replacement crash-order regression coverage.
    - [x] Add focused failing tests for LKG pointer and checkpoint file replacement failure.
    - [x] Implement private replacement-injection helpers for those publish paths.
    - [x] Prove failed replacement preserves the existing durable file and removes temp files.
    - [x] Verify focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Push replacement crash-order regression tests as `4af892f`.
  - [x] Continue Phase 02 with a narrow publish-as-current load/save integration boundary.
    - [x] Add focused failing `ffinder-index-store publish_current_snapshot_generation` tests before production code.
    - [x] Implement `SnapshotStore::publish_current_snapshot_generation`.
    - [x] Prove the saved generation advances `snapshots/current` and loads back exact bytes.
    - [x] Prove validation failure leaves an existing current pointer unchanged.
    - [x] Verify focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Push publish-as-current integration as `6794d6f`.
  - [x] Continue Phase 02 with a narrow publish-as-last-known-good load/save integration boundary.
    - [x] Add focused failing `ffinder-index-store publish_last_known_good_snapshot_generation` tests before production code.
    - [x] Implement `SnapshotStore::publish_last_known_good_snapshot_generation`.
    - [x] Prove the saved generation advances `snapshots/last-known-good` and loads back exact bytes.
    - [x] Prove validation failure leaves an existing LKG pointer unchanged.
    - [x] Verify focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Push publish-as-last-known-good integration as `56f3b46`.
  - [x] Continue Phase 02 with read-only snapshot recovery selection.
    - [x] Add focused failing `ffinder-index-store select_recovery_snapshot` tests before production code.
    - [x] Implement `SnapshotStore::select_recovery_snapshot_segments`.
    - [x] Return current, LKG fallback, or rebuild decisions with structured load errors.
    - [x] Verify focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Push recovery selection as `61744c4`.
  - [x] Add pure in-memory mutable replay in `crates/core-model`.
    - [x] Cover ordered upsert/rename/tombstone/checkpoint replay and unknown-identity rollback behavior.
    - [x] Verify focused RED/GREEN, full `ffinder-core-model`, full repo verification, and `rtk git diff --check`.
    - [x] Push mutable replay checkpoint as `84c589f`.
  - [x] Add filesystem-backed dirty-volume state persistence in `crates/index-store`.
    - [x] Cover missing reads, publish/read with checkpoint, replacement, failed replacement rollback, and malformed dirty-state bytes.
    - [x] Verify focused RED/GREEN, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Push dirty-volume persistence checkpoint as `190715c`.
  - [x] Close Phase 02 core-model gaps.
    - [x] Add project-owned item metadata timestamps and metadata segment persistence.
    - [x] Add pure snapshot schema migration planning scaffold.
    - [x] Verify focused timestamp/migration tests, full `ffinder-core-model`, full `ffinder-index-store`, full repo verification, and `rtk git diff --check`.
    - [x] Push final Phase 02 completion checkpoint.
- [x] Start Phase 03 query language and search engine.
  - [x] Add MVP grammar document before parser code.
  - [x] Add `ffinder-query-engine` crate.
  - [x] Add parser golden tests for literals, phrases, implicit AND, unary NOT, and MVP fields.
  - [x] Add quoted field value coverage for field values containing spaces.
  - [x] Add normalization and candidate index tests.
  - [x] Add evaluator tests for field filters, paging, and cancellation.
  - [x] Add synthetic benchmark corpus harness.
  - [x] Verify focused `ffinder-query-engine`, full repo verification, and diff whitespace.
  - [x] Push Phase 03 checkpoint as `d97b9be`.
- [x] Start Phase 04 service and IPC foundation.
  - [x] Add IPC envelope/version negotiation/status/search/cancellation contract tests.
  - [x] Add minimal `ffinder-ipc` crate with project-owned protocol types.
  - [x] Add in-process service core over Phase 03 query engine.
  - [x] Document the initial Phase 04 IPC protocol contract.
  - [x] Verify focused `ffinder-ipc`, full repo verification, and diff whitespace.
  - [x] Push first Phase 04 checkpoint as `b1ed0ff`.
- [x] Continue Phase 04 with Windows named-pipe transport.
  - [x] Add pipe-name validation, frame codec, and one-shot transport tests.
  - [x] Implement minimal Windows named-pipe server/client adapter around `ServiceCore`.
  - [x] Document the transport boundary and deferred ACL/service-host work.
  - [x] Verify focused `ffinder-ipc`, full repo verification, and diff whitespace.
  - [x] Push named-pipe transport checkpoint as `d277a60`.

## Compacted 2026-12-24

### From Session Log.md

#### 2026-07-03 Phase 05 Dirty Replay Outcome Publication

- Continued Phase 05 with a narrow dirty-state publication helper in `crates/index-store`, pushed as `39044ec`.
- Added `SnapshotStore::publish_dirty_volume_state_from_replay_outcome`, which persists `DirtyVolumeState` only when the replay cycle returns `JournalReplayCycleOutcome::Dirty`.
- Applied and up-to-date replay outcomes are accepted as no-ops for the dirty-state file.
- RED evidence: focused `ffinder-index-store phase05_dirty_replay_outcome` failed on missing `publish_dirty_volume_state_from_replay_outcome`.
- GREEN/final verification passed: focused dirty and non-dirty replay outcome tests passed; full `ffinder-index-store` passed 63 tests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Remaining Phase 05 work: service-hosted live journal reader orchestration, service-visible status refresh after dirty-state publication, directory descendant path-cache invalidation, and high-change-rate stress tests.

#### 2026-07-04 - Phase 10 V1 Hardening Kickoff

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

#### 2026-07-04 - Phase 09 Packaging Release Ops Kickoff

- Continued from pushed Phase 08 checkpoint `7360c22` and progress checkpoint `803c7b4`.
- Source reference: `docs/implementation-phases/09-packaging-release-and-ops.md`.
- First bounded scope: portable ZIP packaging, SHA-256 checksums, release content tests, release workflow scaffolding, release docs/templates, issue templates, and unsigned/MSI preflight metadata.
- Constraint: a real MSI that registers/removes a production service is blocked until the project has a production service executable and installer project. This checkpoint will make that explicit in release metadata and docs.
- RED evidence: `scripts/test-release-packaging.ps1` failed first because `scripts/package-release.ps1` did not exist.
- Implemented portable packaging script, release metadata/checksum generation, CI/release workflows, issue templates, release docs, and alpha checklist.
- Verification passed: `scripts/test-release-packaging.ps1`, `scripts/package-release.ps1 -Version 0.4.0-preview -NoMsi`, `rtk git diff --check`, and full `scripts/verify-rust.ps1`.
- Implementation checkpoint `b7d76ec` was pushed to `origin/phase00-01-foundation-usn-scaffold`.

#### 2026-07-04 - Phase 08 Folder Fallback Foundation

- Continued from pushed Phase 07 checkpoint `d9d6c87` and progress checkpoint `64a8a0e`.
- Added source-aware search row identity in `ffinder-query-engine` and `ffinder-ipc`, preserving existing path-bearing result rows while carrying `unknown`, `volume`, or `folder_root` source tags.
- Added `crates/folder-index` with folder root ids/config, include/exclude rule validation, recursive scan output, cancellation checks, offline state, stale scan reports, and entry limits.
- Added IPC `FolderRoots` request/response plus `FolderRootStatus`/`FolderRootFreshness` and `ServiceState::with_folder_roots`.
- Added CLI `ffinder folders` plus source-tagged search JSON/CSV output, and updated GUI state/shell to display folder roots and result source identity.
- Added `docs/20_folder_indexing_fallback.md` and updated CLI, GUI, docs index, and Phase 08 docs.
- TDD evidence: focused tests were added before implementation for query source rows, IPC roundtrips, folder scanner/rules, CLI folder/source output, and GUI folder/source state.
- Verification passed: focused `ffinder-query-engine --test evaluator`, `ffinder-ipc --test protocol`, `ffinder-ipc --test service_core`, `ffinder-folder-index`, `ffinder-cli --test automation_cli`, `ffinder-gui --test gui_state`; `rtk git diff --check`; and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.
- Implementation checkpoint `7360c22` was pushed to `origin/phase00-01-foundation-usn-scaffold`.

#### 2026-07-04 - Phase 07 GUI MVP

- Implemented `crates/ffinder-gui` with a testable state/view-model boundary and `egui`/`eframe` shell.
- Added fake-IPC GUI tests for status, service unavailable, rebuild required, stale/dirty freshness, search rows, invalid query, permission denied, cancellation, sorting, and metadata warning.
- Kept the GUI as an unprivileged IPC client using existing Phase 06 contracts and named-pipe adapter.
- Added `docs/19_gui_mvp.md`; updated Phase 07, security, docs index, Progress, Tasks, and Obsidian notes.
- Verification passed: focused GUI tests, GUI clippy, GUI package tests, `rtk git diff --check`, and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.
- Implementation commit `d9d6c87` was pushed to `origin/phase00-01-foundation-usn-scaffold`.

#### 2026-07-04 Phase 05 Daemon Live Replay Orchestration

- Added `crates/daemon` as the orchestration crate over `core-model`, `index-store`, `ipc`, `query-engine`, and `winfs-usn`, pushed as `c02a2d5`.
- Added `LiveReplayVolume`, `run_live_replay_tick`, and `run_live_replay_loop`.
- Dirty journal mismatch publishes durable dirty-volume state and returns `ServiceState` with rebuild-required volume status.
- Applied replay loads current snapshot segments, publishes the replayed current generation, advances the replay checkpoint, and returns fresh service status.
- The bounded loop rejects zero limits and has stress coverage for 64 applied change ticks without accumulating per-record history.
- Added `fetch_replay_batch_from_usn_journal`, which uses safe `winfs-usn` journal-read options and bounded collection before mapping owned USN records into replay records.
- RED evidence: focused `ffinder-daemon` failed on missing live replay APIs; focused adapter test failed on missing `fetch_replay_batch_from_usn_journal`.
- GREEN/final verification passed: focused `ffinder-daemon` passed 5 tests; `rtk git diff --check` exited 0; full `scripts/verify-rust.ps1` exited 0.
- Phase 05 daemon checkpoint is pushed. Optional elevated/manual NTFS smoke remains outside this non-elevated controller shell.

#### 2026-07-04 - Phase 06 CLI and automation kickoff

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

#### 2026-07-04 - Phase 06 negotiation and Ctrl+C hardening

- Reopened Phase 06 to close two remaining gaps before Phase 07 handoff.
- RED evidence: focused `ffinder-cli --test automation_cli` failed on missing `CliCancellationSignal` and `run_with_ipc_and_cancellation`.
- Added explicit IPC protocol negotiation before service-backed CLI commands.
- Added safe Ctrl+C console handler wiring through the `ctrlc` crate plus an injectable `CliCancellationSignal` test boundary.
- Added CLI coverage proving negotiation precedes command requests and Ctrl+C-triggered search cancellation sends a `Cancel` request with a cancellation ID.
- Updated `docs/18_cli_reference.md` and `docs/implementation-phases/06-cli-and-automation.md`.
- Focused GREEN evidence so far: `ffinder-cli --test automation_cli` passed 13 tests.
- Final verification: focused `ffinder-cli --test automation_cli` passed 13 tests; focused `ffinder-cli --test scan_cli` passed 7 tests; `rtk git diff --check` exited 0; full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` exited 0.
- Pushed Phase 06 hardening as `fb274c4`.

#### 2026-07-05 - Phase 10 GUI Profile Controls

- Continued from pushed Phase 10 progress checkpoint `66d87cf`.
- Scope: explicit GUI profile-file controls over the project-owned `ffinder-user-profile` format.
- RED evidence: focused `ffinder-gui --test gui_state` failed on missing `set_profile_path`, `load_profile`, `save_current_search_filter`, `save_bookmark`, and profile view getters.
- Implemented GUI state support for loading saved filters/bookmarks, saving current search text as a named filter, and saving named bookmark paths to caller-provided local profile files.
- Added a modest Settings view surface for profile path, load, save current search, save bookmark, saved filters, and bookmarks.
- Verification passed: focused GUI state tests, focused GUI clippy, `rtk git diff --check`, and full `scripts/verify-rust.ps1`.

#### 2026-07-05 - Phase 10 Diagnostics Collect

- Continued Phase 10 with a read-only diagnostics CLI slice.
- RED evidence: focused `ffinder-cli --test automation_cli diagnostics_collect_json_combines_status_and_folder_root_state` failed with usage exit `2` before the command existed.
- Implemented `ffinder diagnostics collect` over existing IPC contracts: negotiate once, request `Status`, request `FolderRoots`, and render combined human/JSON/CSV diagnostics.
- Updated CLI reference, user guide, troubleshooting guide, and V1 power-feature docs.
- Verification passed: focused diagnostics test, full CLI automation, focused CLI clippy, `rtk git diff --check`, and full `scripts/verify-rust.ps1`.

#### 2026-07-07 - Service Host Config Foundation

- Continued remaining-work remediation Track 1 Task 1.1 with TDD.
- RED evidence: focused `ffinder-service-host --test config` failed on missing `ServiceHostConfig`, `ServiceHostConfigError`, and `default_folder_root_config_path`.
- Implemented `crates/ffinder-service-host` with a config parser for `--pipe`, `--folder-root-config`, and `--request-limit`, validating project-owned `ffinder-*` pipe segments through `ffinder-ipc`.
- Added the `ffinder-service-host` binary entry point that parses configuration and reports startup argument errors.
- GREEN/final verification: focused config tests passed 3 tests; focused service-host clippy passed; `rtk cargo fmt --all` passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: Track 1 Task 1.2, a bounded named-pipe service loop over persisted folder-root config.

#### 2026-07-07 - Bounded Service Host Loop

- Continued remaining-work remediation Track 1 Task 1.2 with TDD.
- RED evidence: focused `ffinder-service-host --test serve` failed on missing `run_service_host_request_count`.
- Implemented `run_service_host_once`, `run_service_host_request_count`, `ServiceHostReport`, and `ServiceHostError`.
- The service host builds `ServiceCore::with_folder_root_config_file` from the configured persisted folder-root config path and serves bounded named-pipe requests through the existing IPC transport.
- Updated the binary entry point to run the bounded loop, using `--request-limit` when provided.
- GREEN/final verification: focused serve test passed 1 test; full `ffinder-service-host` tests passed 4 tests; focused service-host clippy passed; `rtk cargo fmt --all` passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: Track 1 Task 1.3, package `ffinder-service-host.exe` in portable release artifacts with honest non-installed service metadata.

#### 2026-07-07 - Service Host Portable Packaging

- Continued remaining-work remediation Track 1 Task 1.3 with TDD.
- RED evidence: `scripts/test-release-packaging.ps1` failed because release metadata did not label the service host as included.
- Updated `scripts/package-release.ps1` to build and copy `ffinder-service-host.exe` into portable ZIP artifacts.
- Added release metadata `service-host=included` while keeping `msi=not-built` and `service-installer=not-included`.
- Updated user, admin, and known-limitations docs to explain explicit foreground service-host testing and the absence of installed Windows service lifecycle.
- GREEN/final verification: packaging test passed; real temp-output package build with `-NoMsi` produced ZIP/checksums/metadata; `rtk cargo fmt --all` passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: Track 2.1, add a pure Windows service lifecycle planning model. MSI workflow polish remains deferred by user direction.

#### 2026-07-07 - Service Lifecycle Planning Model

- Continued remaining-work remediation Track 2 Task 2.1 with TDD.
- RED evidence: focused `ffinder-service-host --test lifecycle_plan` failed on missing `ServiceLifecycleAction`, `ServiceLifecycleError`, and `plan_service_lifecycle_action`.
- Implemented pure lifecycle planning types for install/start/stop/uninstall actions around the packaged `ffinder-service-host` executable and config path.
- The planner validates absolute executable/config paths and does not touch the filesystem or call the Windows Service Control Manager.
- Updated admin and remaining-work docs to show that the pure planner exists while SCM adapter wiring remains open.
- GREEN/final verification: focused lifecycle tests passed 4 tests; full `ffinder-service-host` tests passed 8 tests; focused service-host clippy passed; `rtk cargo fmt --all` passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: Track 2.2, add a Windows-only SCM adapter behind a safe boundary.

#### 2026-07-07 - Windows SCM Adapter Boundary

- Continued remaining-work remediation Track 2 Task 2.2 with TDD.
- RED evidence: focused `ffinder-service-host --test scm_adapter` failed on missing `ServiceManager`, `ServiceManagerError`, and `WindowsServiceManager`.
- Implemented pure SCM helper coverage for quoted service binary path construction, lifecycle action validation, and Win32 operation/code error mapping.
- Implemented Windows-only SCM FFI for install/start/stop/uninstall behind `WindowsServiceManager`, with private handles and RAII close behavior.
- Added ignored live SCM smoke coverage for elevated install/uninstall and ADR 0002 for the unsafe boundary.
- GREEN/final verification: focused SCM adapter tests passed 3 tests with 1 ignored live smoke; full `ffinder-service-host` tests passed 11 tests with 1 ignored; focused service-host clippy passed; `rtk cargo fmt --all` passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: Track 2.3, add a manual SCM smoke checklist.

#### 2026-07-07 - Manual SCM Smoke Checklist

- Continued remaining-work remediation Track 2 Task 2.3.
- Added elevated SCM adapter smoke instructions to the alpha release checklist, including artifact placement, config directory setup, ignored adapter test execution, and future `sc.exe query/start/stop/delete` commands.
- Added troubleshooting guidance for SCM smoke failures and stale service registrations.
- Identified and recorded a sharper blocker: current `ffinder-service-host.exe` is a foreground host, not a true Windows service entry point, so start/stop/reboot-start behavior cannot be claimed until it reports status to SCM.
- Updated remaining-work inventory to track the true service entrypoint prerequisite.
- Verification: `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: add a true Windows service entrypoint for SCM start/stop, then run or document elevated smoke evidence.

#### 2026-07-07 - Windows Service Entrypoint

- Continued remaining-work remediation Track 2 service-entrypoint mitigation with TDD.
- RED evidence: focused `ffinder-service-host` tests failed on missing `--windows-service` config support and missing pure Windows service runtime status APIs.
- Implemented `--windows-service` parsing and updated SCM service binary path construction to register that mode.
- Added a Windows-only service runtime boundary using `StartServiceCtrlDispatcherW`, `RegisterServiceCtrlHandlerW`, and `SetServiceStatus`, with pure pending/running/stopped status mapping tests.
- The service runtime hosts the existing named-pipe service loop and accepts stop/shutdown control notifications, but elevated live SCM smoke has not been run from this shell.
- GREEN/final verification: focused service-host tests passed 14 tests with 1 ignored live smoke; focused service-host clippy passed; `rtk cargo fmt --all` passed; `rtk git diff --check` passed; full `scripts/verify-rust.ps1` passed.
- Next: run the clean-machine elevated SCM smoke checklist and record install/query/start/stop/delete evidence; then harden graceful stop/cancellation for active IPC work if needed.

#### 2026-07-07 - Folder Watcher Runtime Boundary

- Continued remaining-work remediation Track 3.1 while avoiding MSI/installer workflow.
- RED evidence: focused `ffinder-daemon --test folder_watch_runtime` failed on missing folder watcher runtime APIs.
- Implemented `FolderWatcherEvent`, `FolderWatcherRuntime`, `ScriptedFolderWatcherRuntime`, bounded poll limits, poll reports, and `dispatch_folder_watcher_poll_once`.
- The new daemon boundary dispatches polled events through existing `ServiceCore` `FolderRootWatchEvent` requests and rejects oversized polls before mutating service state.
- GREEN evidence so far: focused watcher runtime tests passed 2 tests; focused daemon clippy passed.
- Remaining in Track 3.1: live OS watcher adapter and service-host watcher loop hosting.

#### 2026-07-07 - Folder Reconciliation Scheduler Boundary

- Continued remaining-work remediation Track 3.2 while avoiding MSI/installer workflow.
- RED evidence: focused `ffinder-daemon --test folder_reconciliation_scheduler` failed on missing reconciliation scheduler APIs.
- Implemented `FolderReconciliationScheduler`, fake-time due-root selection, `FolderReconciliationTickLimits`, bounded dispatch reports, and forced `ServiceCore` `FolderRootReconcile` dispatch.
- The scheduler rejects zero limits and oversized due-root sets before dispatching, so it cannot spin through unbounded reconciliation work in one tick.
- GREEN evidence so far: focused scheduler tests passed 3 tests; focused daemon clippy passed.
- Remaining in Track 3.2: production service-host loop hosting for the scheduler.

#### 2026-07-07 - Windows Folder Watcher Adapter Boundary

- Continued remaining-work remediation Track 3.1 with the live Windows watcher adapter boundary.
- RED evidence: focused `ffinder-daemon --test folder_watch_runtime` failed on missing `FileNotifyParseError`, `parse_file_notify_information`, `WindowsFolderWatcherConfig`, `WindowsFolderWatcherError`, and `WindowsFolderWatcherRuntime`.
- Implemented a safe `FILE_NOTIFY_INFORMATION` parser with malformed-header, malformed-offset, odd-name-length, UTF-16, and unknown-action errors.
- Implemented `WindowsFolderWatcherRuntime` using private `CreateFileW`/`ReadDirectoryChangesW` FFI and a private RAII directory handle; raw handles and OS buffers do not cross the public boundary.
- Added ignored live watcher smoke coverage and ADR 0003 for the unsafe boundary.
- GREEN evidence so far: focused watcher runtime tests passed 6 tests with 1 ignored live smoke; the ignored temp-directory live watcher smoke passed when run explicitly; focused daemon clippy passed after internal `&Path` cleanup.
- Remaining in Track 3.1: service-host watcher loop hosting and live network/removable validation.

#### 2026-12-21 19:36 Release readiness
Reviewed 39d39c4. See docs/36_release_readiness.md. Rust verification and packaging passed. Reproduced scheduler starvation and failed-write state divergence. No source fixes or live installation.

#### 2026-12-21 20:47 Root correctness
R1/R2 and bounded watcher buffering implemented locally. 453 tests passed with strict Clippy and formatting. See docs/36_release_readiness.md for remaining gates.

#### 2026-12-21 21:03 Private search preview
Owner-only pipe, client and server identity checks, LOCALAPPDATA defaults, ZIP-only release and packaged documentation. 456 passed, six ignored. Optimized ZIP same-account search smoke passed. Two-account checks pending.

#### 2026-12-21 21:30 Phase 3 reliability
Background scanning, active cancellation, watcher registration, UTC date filters, partial coverage and diagnostics. 463 tests passed with 7 ignored. See docs/34_v1_baseline_results.md for two live runs. Optimized ZIP passed extended smoke checks.

#### 2026-12-21 21:53 Phase 4 hardening
467 tests passed, eight ignored. New live stress fixture found Windows path separators and local HUD validation found the hidden redraw issue. Fixed both. See docs/34_v1_baseline_results.md for short-run results. VM stayed off and no eight-hour run was launched.

#### 2026-12-21 22:12 Phase 5 tray and candidate
Custom tray, metadata, background removal and candidate checklist. Local previous/current/previous ZIP rollback passed for settings and search. 473 tests passed. Direct notification-area interactions remain open.

#### 2026-12-21 22:32 Phase 6 usability and security checks
Applied approved UI plan. Verified 482 tests, packaged preview, junction fixture and local rollback. See docs/37_phase6_validation.md.

#### 2026-12-21 23:00 Phase 7 local qualification
Independent AI review findings remediated and rechecked. See docs/38_phase7_qualification.md. 494 default tests passed, three opt-in tests passed separately. ZIP and metadata verified. Machine VM and overnight run left off.

#### 2026-12-21 23:10 Live search
120 ms edit debounce, cancel prior work and retain latest input. Four regression tests and live GUI checks passed. Private-preview.8 packaged and verified.

#### 2026-12-22 07:09 Live result refresh
Private-preview.9. Verified standing filtered search during create and rename. Regression tests cover reconnect, Stop, selection and empty matches.

#### 2026-12-22 08:09 Phase 10 indexing and persistence
Verified and saved 8dccf76 before Phase 10. Local implementation ab98845. User chose per-user default caching with clear and disable. See docs/39_index_scalability_and_persistence.md. 518 default tests passed. VM and overnight run left off.

#### 2026-12-22 Phase 11

Phase 11 committed locally as 3fa869f. [Crash recovery evidence](../docs/40_crash_recovery.md). Interrupted cache clear and disable resume before restore. A locked obsolete snapshot cannot block invalidation of another root. Formatting, strict Clippy and 525 tests passed with 11 ignored. Both optimized crash tests passed with ten forced service stops. ZIP hashes, smoke, packaging fixture and clean Preview 10 to 11 to 10 rollback passed. No push or deployment. Phase 12 security and compatibility review. Check cache permissions and downgrade behavior with pending markers using isolated fixtures. Keep VM off and overnight tests stopped.

#### 2026-12-22 Phase 12 local checks

Phase 12 local checks committed as 14adf3d. [Security and compatibility report](../docs/41_local_security_and_compatibility.md). Enabled cache policies migrate to v2. Use Disable and clear before downgrading. 527 passed, 11 ignored. Both optimized crash tests passed. Recovered three zero-filled docs and regenerated package metadata after interruption. Verified package hashes and rollback to both Preview 10 and 11 with blocked and completed cleanup. Phase 13 short local performance checks only. Keep the VM off and do not start an overnight test.

#### 2026-12-22 Phase 13

Phase 13 local work committed as 52a4522. [Drive setup and local performance](../docs/42_setup_and_performance.md). User chose fixed drives preselected and removable drives optional. Confirm before saving paths and exclusions. Existing locations untouched. 530 tests passed, 11 ignored using target/phase13-check after stale MSVC symbols failed. Optimized crash and setup tests passed. 100k-file warm p95 16.25 ms. Nine roots, 816 searches, 13 cycles. ZIP hashes and blocked subfolder recovery verified. Phase 14 UX and accessibility. Check actual tray setup, keyboard, screen reader and display scaling with disposable profiles. Keep VM off, no overnight workload and no enrolling personal drives.

#### 2026-12-22 Phase 14

Preview 14 committed locally as 8da4e6b. [Reindex and scale](../docs/43_reindex_and_scale.md). Settings Reindex forces each configured location and reports warnings. Compact rows support two million synthetic short paths within the shared budget. 534 passed, 11 ignored. Four optimized service tests, 2M synthetic build and restore, 500k long-path replacement, ZIP hash and live cleanup checks passed. No personal drives scanned. Continue physical UX and accessibility qualification of first-run setup and Reindex. Keep VM off, no overnight workload and no enrolling personal drives.

#### 2026-12-22 Phase 15

Preview 15 committed locally as d6b5da7. [Desktop review](../docs/44_desktop_qualification.md). Compact results, restored search focus, arrow navigation, Escape and zoom-independent geometry. 535 passed, 11 ignored. Four optimized service tests and ZIP smoke passed. Live setup, Tab, Reindex, zoomed selection and tray close/relaunch checked with temporary files. Phase 16 local packaging and installer upgrade readiness. Keep VM off, no overnight workload and no enrolling personal drives. Track remaining tray icon, Explorer and assistive technology checks.

#### 2026-12-22 Phase 16

Preview 16 committed locally as 800c1ea. [Per-user installer and audit](../docs/45_installer_readiness.md). Machine-wide fixture retired. ZIP only for private testing. No installation or push. 535 passed, 11 ignored. Four optimized service tests, six MSI database versions, actual 22-file MSI payload, ZIP hashes and 15 to 16 to 15 rollback passed. Updated RustSec database, resolved four of six findings. Two quick-xml matches outside Windows tree remain. Prepare isolated lifecycle checks for login startup cleanup, real MSI install, downgrade, uninstall and reinstall. Keep VM off, no overnight workload and no host install unless instructions change.

#### 2026-12-22 Phase 17

Private Preview 17 committed locally as 8d160f3. [MSI lifecycle](../docs/46_installer_lifecycle.md). Installed startup is an optional MSI feature with separate ownership. ZIP only for users. 536 passed, 11 ignored. Four optimized service tests, seven database fixtures, checksum and reversed pair rejection, two real-payload preflights and 16 to 17 to 16 portable rollback passed. No live MSI installation. Next installation milestone requires a disposable clean guest. Keep VM off, no overnight workload and no host install unless instructions change. Safe local work includes remaining dependency and security review.

#### 2026-12-22 Live host test

[Live host qualification](../docs/46_installer_lifecycle.md) at 3fccfb1. User authorized one temporary MSI lifecycle on this PC. Both packages contained Preview 17 binary 8d160f3. VM stayed off. 536 passed, 11 ignored, four optimized integration tests passed. Live install, upgrade, explicit downgrade rejection, uninstall, reinstall and final uninstall verified. Test settings preserved then moved out of the active profile to local temporary evidence. Verify actual replacement across different executable builds, locked-file handling and repair in an isolated environment. No unattended overnight run or VM startup authorized.

#### 2026-12-22 Phase 18

Preview 18 at 2f523f5. [Distinct executable upgrade and repair](../docs/47_upgrade_and_repair.md). New startup status verifies the actual installed sign-in command. 537 passed, 11 ignored. Four optimized service tests and eight MSI database checks passed. Live 17 to 18 upgrade, installed binary lock preflight, locked MSI failure 1619, repair, blocked downgrade, reinstall, uninstall and portable rollback verified. Clean host confirmed. Focus on release gates still testable locally. Running-app replacement and mid-transaction failure tests can affect reboot state and should use an isolated guest. No unattended overnight run or VM startup authorized.

#### 2026-12-22 Phase 19

Phase 19 at c65e904. [Endurance measurements](../docs/48_endurance_and_resources.md). Service-only resource sampling and restart verification. Preview 18 binary unchanged. 537 active tests passed, 11 ignored. 361 s churn, 75 s idle, 61 cycles, 3,852 searches, p95 38.45 ms, worst convergence 6.214 s, peak working set 23.54 MiB. All 9,216 files verified before and after restart. Follow-up confirmed nine snapshots. No workload left running. Full eight-hour run requires a change to the prior short-run instruction. Keep VM off. Separate remaining release gates include two-account isolation, clean OS tests, actual sign-in and trusted signing.

#### 2026-12-22 Phase 20

Preview 20 code d74565d. [Publisher and security review handoff](../docs/49_publisher_readiness.md) at 7c1764f. AI review and guard fixes landed. No human approval or signature. 539 active tests passed, 11 ignored. Four optimized integration tests and packaging passed. All 24 extracted ZIP files matched. SignTool accepted six Microsoft runtime DLLs. Official mode rejected unsigned application. Confirm scope if user meant all four checks. Obtain independent human review and approved signing identity. No credentials in chat. Keep VM off and no overnight workload pending explicit instruction.

#### 2026-12-22 Repository preservation

Both branches started at 39d39c4 on origin. Verified the prior main tip f579bc1 and Preview 20 handoff 7c1764f on separate origin branches. The prior main history includes task10-quality-baselines. No binaries or release artifacts were published.

#### 2026-12-22 Main branch selection

The user approved Preview 20 for main after both histories were backed up. Retain the previous main tip f579bc1 and the Preview 20 tree 2073615 in the ancestry. The only changes to the chosen tree are these progress notes. No release tag or deployment requested.

#### 2026-12-22 Preview 20 installer

Built the unsigned per-user Preview 20 MSI for local evaluation at target/phase20-installer/FFinder-0.0.0-private-preview.20-windows-x64.msi from the verified Preview 20 binary. All 22 payload files, MSI database, SHA-256 and read-only 18 to 20 preflight passed. No installation or publication.

#### 2026-12-22 Phase 21

Preview 21 at 533b349 on the audit worktree. [Live file browsing](../docs/50_live_file_list.md). Empty search lists files by full path with 100-row virtual paging and a provisional first-scan view. 546 passed, 11 ignored. Real process paging, exclusion, change and restart checks passed. Cold scan returned growing counts. Automated wheel tests passed at two widths. All 22 MSI files verified. Preview 20 to 21 read-only preflight passed. Get feedback on Preview 21 and confirm real desktop scrolling when Windows is unlocked. Upgrade both GUI and host together. Do not stop or change the user installation without approval.

#### 2026-12-23 Audit quick wins

Checked the audit's first-priority items against the code, then implemented them test-first. A finished search now signals an auto-reset event instead of waiting for the 5 ms poll. Scans and snapshot retirement still poll. Query evaluation stops one match past the page, normalizes predicates once, and uses trigrams for path:. The CLI accepts -term and --, but still rejects unknown long options so typos do not become search text. Nine crates without unsafe code now forbid it. 554 passed, 11 ignored. Warm search p95 16.259 ms before, 0.251 ms after. Committed on the audit branch.

#### 2026-12-23 Incremental watcher design

The user approved an overlay design with full scans for folder changes. The 2 s watcher tick adds to the 1.5 s scan, so the plan includes a wake signal. Spec and six-task plan are in docs/superpowers. The plan's code has not been compiled.

#### 2026-12-23 Incremental file edits

Implemented the approved overlay plan in five code commits. A 300-round random edit test matches a fresh scan each round. The live host test passed ten repeats. The first benchmark run missed the 500 ms target because its rename falls inside the startup catch-up scan, so renames after startup are now measured separately and meet it. The earlier early-exit commit had made the cancel test unreliable: its query now filled a page and finished before the cancel arrived. The test query was corrected and passed 20 debug and 10 release repeats.

#### 2026-12-23 Preview 22 build

Built the unsigned per-user Preview 22 MSI and ZIP in target/phase22-installer from 6a8389c. Checksums, MSI database, payload comparison and the read-only 21 to 22 preflight were checked. Not installed or published. The user also asked for opt-in updates from GitHub releases. The design is awaiting a decision.

#### 2026-12-23 Update notice

The user chose a project-owned signing key and approved the notice. Recorded ADR 0007, added opt-in daily checks through the Windows curl.exe, and stamped release versions into the executable. A local server test confirms no request before consent and one per day. Built Preview 23 without installing it. The signing key was not created.

#### 2026-12-23 Public repository and signed updates

Published the project in a new public repository after rewriting history to remove a personal email address. Added signed update installation. Rehearsing it exposed an older bug: about one in twenty tray starts never started the background service, because the child process inherited dead console handles. After the fix, 138 starts had no failure.

#### 2026-12-23 Release 0.4.0 and sorting

Published 0.4.0 with the signing key of the publisher. Added sorting by every column in the service, so it covers the whole index, and decimal size units. The protocol is now version 5 and still reads older messages.

#### 2026-12-23 Release 0.4.1 and the first real update

Published 0.4.1. An installed 0.4.0 found it, downloaded it, checked the signature, installed it and restarted. Folder settings were unchanged. Automatic installation is not tested with a public release yet.

#### 2026-12-23 - Smooth window and update notifications

- Moved window drawing from OpenGL to Direct3D 12 (ADR 0008). The window position is saved once after a move instead of on every frame.
- The path column fills the free width, dragged column widths stay, and the next rows load before they are needed.
- Removed two spinners that redrew the window constantly or moved the header.
- A Windows notification announces each new version once. Checked with the real notification and its click.
- Starting in the tray no longer leaves the window open. It is still visible for about 15 ms.
- Checks: 595 tests passed, 12 ignored; workspace lint and release packaging passed.
- The computer restarted during a build. Windows named the network adapter driver `rtux64w10.sys`. No project files were damaged.

#### 2026-12-23 - Folder changes without full scans

- Created, renamed and deleted folders update the index on their own.
- Real drives showed endless full scans of the system drive. Causes: denied files, short names and a full index budget. All three are fixed.
- With all fixes, 529 of 530 small updates were applied in four minutes. After the first scans, processor use was about a quarter of one core and memory about 945 MB.
- 598 tests and the packaging check passed. Not run: a longer endurance run with the final code.

#### 2026-12-23 - File times and scan cost

- Added the time to the modification date and a new creation time column. `modified:` filters now use local days.
- One full pass over three drives: 9.9 million files, 1.7 million folders, 8 million file system calls, 1.5 GB of folder listings, at least 568 MB read from disk.
- Reading folders with eight threads instead of one took 1.0 s instead of 6.0 s for 477,000 files, at about the same total work.
- The change journal of the system drive, 309,000 records over three hours, was read in 0.1 s without administrator rights. Finding its 5,020 folders took 0.4 s.

#### 2026-12-23 - Release 0.4.3 and the change journal

- Published 0.4.3.
- Scheduled checks read the change journal without administrator rights (ADR 0009). Full scans remain for each start, once a day, and when the journal cannot tell.
- The random edit test now also compares an index that learns only from the journal with a fresh scan.
- Real drives, checks every minute for the test: system drive 0.8 to 1.3 s per check, full scan 32 to 74 s. The third drive does not fit into the index. Its failed scans fell from 239 in 220 s to 3 in 130 s after adding a pause.
- 600 tests passed, 12 ignored; lint and packaging passed. Not run: a long endurance run, and the daily scan.

#### 2026-12-23 - Compact index and parallel scan

- Replaced full paths and the three-letter index with distinct names and a folder tree (ADR 0010). One million synthetic entries went from 316 MB to 62 MB.
- Three real drives, 11.16 million entries: 580 MB. Most searches took less than 0.2 s, a regular expression over everything 2 to 3 s, one changed file 32 ms.
- A rare term is slower than before in a small index: about 30 ms instead of 0.1 ms per million entries.
- An existing test found a wrong order for roots that write the drive letter differently. Fixed.
- Reading folders on four threads cut the first scan of all three drives from 240 s to 140 s, with another copy of FFinder running.
- Not run: long endurance run, spinning disks, the daily scan.
- Published 0.4.4. The update from an installed 0.4.3 and the window with the full index are not checked yet.

## Compacted 2026-12-30

### From Session Log.md

#### 2026-12-23 - Restart without a full scan

- The saved index holds the journal position and is kept for partly readable drives too. Changes go to a second small file about every 30 minutes (ADR 0011).
- Real drives: first start 138 s, restarts after a hard stop 6 s until everything is searchable, 7 to 8 s until the two large drives are checked. Memory peaks at 1.2 GB while loading and settles at about 560 MB.
- One host test failed once with "Access is denied" while moving a folder from outside the watched root. It passed 12 of 12 repeats. That step now retries like the one after it.
- 606 tests passed, 12 ignored, plus two large index benchmarks and packaging. Not run: a start right after a reboot, an expired journal on a real drive, the daily scan, endurance.

#### 2026-12-23 One-line install

- Added `scripts/install.ps1`, a one-line command in the README and a CI step that runs the script on a clean runner.
- It stays a per-user background process. The machine-wide Windows service remains disabled.
- The first real run failed with Windows Installer code 1603: 0.4.4 was already installed from the updater's `update.msi`, and Windows Installer looks for that name. The script now skips the package when the same version is installed.
- Passed on this PC: fresh install, upgrade from a running 0.4.3, same version again, refusal of a damaged download and of a running portable copy, and the packaging check.

#### 2026-12-23 Release 0.4.5

- Pushed `cdf60e9` to public `main` and to `release/0.4.0` in the private archive. The GitHub check passed, including the one-line install on a clean runner.
- The user signed 0.4.5. It is public and the latest release. Downloaded files match their checksums and the signature is valid.

#### 2026-12-23 Window redesign

- New look and layout for search, settings, setup and index status. See `docs/19_gui_mvp.md`.
- Queries gained file categories, extension lists and size units.
- The longest category list took 91 ms over two million names in a release build.
- 614 tests, clippy and the packaging check pass. Not pushed or released.

#### 2026-12-23 Release 0.4.6

- The first signed build was not published, because the GitHub check failed on a new Rust 1.100 warning. Fixed, rebuilt and signed again.
- 0.4.6 is public and the latest release. Downloaded files match their checksums and the signature is valid.

#### 2026-12-23 Best matches first and keyboard shortcut

- New order `Relevance` in the query engine and IPC protocol 7. The CLI keeps path order.
- Shortcut through `RegisterHotKey` on the tray thread, see the amendment in ADR 0005. It needs two of Ctrl, Alt and Shift, so that keys such as Ctrl+C stay free.
- Best match over two million names: 166 ms for one letter, 284 ms for two words, 33 ms for a filter only.
- Not tested: the shortcut in the running app, because the user's FFinder was in use. Not pushed or released.

#### 2026-12-23 New logo

- Original drawing: a lens whose result rows form an F, with the best match in yellow. `assets/ffinder.svg` is the source from 32 pixels up, `assets/ffinder-small.svg` below.
- `ffinder.ico` and `ffinder.png` were rendered from both. `assets/social-preview.png` must be uploaded by hand in the GitHub repository settings.

#### 2026-12-24 Release 0.5.0

- Pushed `fc918e9` to public `main` and to `release/0.4.0` in the private archive. The GitHub check passed.
- The user signed 0.5.0. It is public and the latest release. Downloaded files match their checksums and the signature is valid.
- The packaged program was not run live before the release, because the user's FFinder was in use.

#### 2026-12-24 Useful type column

- Type shows the category and extension, and sorting follows that text. The Location column is removed. Old profiles still load, and a saved type column gets wider.
- `SortField::Source` stays in the IPC protocol so that the numbers of the other orders do not change.
- Sorting two million matches by type took 5.3 s at first, because every comparison worked out the type again. Values are now read once per row: 0.48 s.

#### 2026-12-24 Processor use and folder sizes

- Cause 1: every batch of changed paths looks through all rows of the drive, 90 to 200 ms on C:, and the next batch started at once. A pause of nine times that duration now follows.
- Cause 2: one unreadable path in a batch of 953 discarded the batch and started a full scan with about three cores. Such a batch now asks the change journal. A scan after a failed journal check waits its turn.
- Measured side by side on copies of the real C: index for 55 seconds: 9 to 177 CPU seconds before, 3.7 after.
- Folder sizes are added up from the folder tree and joined with recent changes. They drive the Size column, sorting and `size:`. The random edit test found a wrong size for folders known to only one of the two layers, which is fixed.
- 627 tests, clippy with Rust 1.96 and 1.100.1, and the packaging check pass. The window was not checked in screenshots. Not pushed or released.

#### 2026-12-24 Release 0.5.1

- The user signed 0.5.1, built from `86c56cd`. It is public. Downloaded files match their checksums and the signature is valid.

#### 2026-12-24 Eight features for 0.6.0

- File actions, disk space page, duplicate search, preview, typo correction, everyday filters, opened files first, and an earlier save of the journal position.
- Pictures come from the Windows thumbnail service in a separate process, without its cache. This avoids a picture decoder in FFinder.
- Duplicates need no hash library. A quick value of both ends sorts out most files, then every byte is compared. Hard links and files that are only online are skipped.
- The first draft of the disk space page offered the Recycle Bin for a whole drive. It no longer does.
- Not tested: dragging with a mouse, pasting copied files, and a duplicate search over a real drive.

#### 2026-12-24 Release 0.6.0

- Pushed `47cffc8` to public `main` and to `release/0.4.0` in the private archive. The GitHub check passed.
- The user signed 0.6.0. It is public and the latest release. Downloaded files match their checksums and the signature is valid.
- The packaged program was not run live before the release, because the user's FFinder was in use.

#### 2026-12-24 Disk space map

- The user asked for a map of the used space and a switch between the views. The map asks for everything of at least 1/20,000 of the space inside a folder, in at most about 4,000 rows for each location. One page takes 80 ms on two million made-up files.
- Found in a screenshot: every save of the settings went back to the search page, because the profile does not know the disk space page. Release 0.6.0 has this fault, for example after opening a file or resizing the window there.
- Two tests failed now and then. Windows lists the new time of a folder up to a second late, which looked like a difference between scans. A pipe helper gave up after one second. Both tests are fixed; the program was right.
- All tests, clippy with Rust 1.96 and 1.100.1, and the packaging check pass. The map was not tried with a real drive.

#### 2026-12-24 Review of all code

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

### From Tasks.md

#### Tasks

- [x] Finish 0.8.0 milestone A, verify locally and push the source.
- [x] Design the ten file tools and map them to four implementation milestones.
- [x] Complete an independent review of the design and plans, correct the documents, and verify coverage before starting any code.
- [x] Implement the approved 0.7.0 scope and verify local builds, packaging, workload and benchmarks.
- [x] Push the source from the public history and stage a draft release.
- [x] Verify and upload the publisher's signature, publish v0.7.0 and verify downloads.
- [x] Let users choose whether FFinder opens its window, runs in the background or stays off at Windows sign-in.

## Archived Done Items

### 2026-12-21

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

## 2026-12-21 Prior roadmap and handoff before release review

# FFinder

> 2026-07-26: `next-iteration` worktree created from the unified-app-shell baseline. The approved roadmap is recorded in `docs/superpowers/plans/2026-07-26-next-iteration.md`; Task 1 clean-VM evidence remains externally gated, and implementation begins with independent lifecycle recovery work.

> 2026-07-26: Tasks 2 and 3 are complete and review-approved (`0598206`, `e1a16d4`, `b8c7678`, `2f6419d`). Folder-root Settings uses only existing negotiated IPC requests with action gating and strict response/id correlation; GUI regressions cover disconnected refresh and mismatched replies. Focused suites and `scripts/verify-rust.ps1` passed. Next: Task 4 persisted user-facing preferences; clean-VM evidence remains blocked on an elevated guest session.

> 2026-07-30: All branch work is consolidated on `main`. `main` was fast-forwarded to `next-iteration` (46 commits, no merge commit needed) and pushed to `origin/main` (`74073ce..2dc76d3`). `CLAUDE.md` repository guidance was added as `2dc76d3`. Full `scripts/verify-rust.ps1` is green at that head. All feature worktrees and merged local branches were pruned; `main` is the only branch and the only worktree. Development now proceeds directly from `main`. Note: the clean-VM smoke that was previously listed as a merge gate is now a release gate — the merge happened ahead of it at the user's direction.

> 2026-07-30: Task 1 (clean-VM evidence) is postponed at the user's direction; it stays a release gate. Task 4 was found already delivered by `4a1b74e` with only its plan checkboxes unticked. Task 5 (actionable tray/HUD service-state UX) is complete on `main`: a two-layer model separates connection-scoped states from per-root advisories, so one offline root no longer reads as a degraded service. Full `scripts/verify-rust.ps1` green — 424 tests, 0 failures.

> 2026-07-30: Task 6 (keyboard-first HUD actions) is complete on `main`. Result selection lives in `FFinderGuiState` with clamping (no wrap), cleared on a new search and retained across paging; a `GuiShell` trait abstracts the Explorer/clipboard boundary so actions and their error feedback are testable, and the row buttons select-then-activate through the same path as the keyboard. Arrows move, `Enter` opens, `Ctrl+Enter` reveals, `Ctrl+C` copies; activating keys are suppressed while the search box has focus. Reopening the HUD restores caret focus once while results and highlight persist. The sort test caught a real defect — `apply_sort` moved rows while the highlight kept its old index, silently selecting a different file — now the highlight follows the selected path. Full `scripts/verify-rust.ps1` green — 436 tests, 0 failures.

> 2026-07-30: Task 7 (batched watcher changes with safe reconciliation fallback) is complete on `main`. `coalesce_folder_watch_events` collapses a poll into one `RootWatchOutcome` per root — `Targeted` with changes deduplicated by kind and path, or `FullReconcile` with a reason — so a 25-event burst on one path now costs one service request instead of 25. Escalation is strictly per root: overflow, offline/online transitions, ambiguous renames, paths outside the configured root, unknown root ids, and dropped events each force a rescan of that root alone. Reasons reuse the existing watch-event vocabulary, so no second status protocol was added; `ServiceCore::folder_root_paths` was added for path validation. Behavior change worth knowing: an over-limit poll used to return `EventLimitExceeded` and leave affected roots `Fresh`, which claimed freshness the service could not back up after dropping events — it now marks them stale for rescan, while a zero limit remains a configuration error. Startup forced reconciliation and offline-root backoff are unchanged. Full `scripts/verify-rust.ps1` green — 450 tests, 0 failures. Next: Task 8, operational diagnostics and recovery visibility.

## Resume Snapshot

A configurable MSI installer was added on branch `unified-app-shell` (spec `docs/superpowers/specs/2026-07-23-msi-installer-design.md`, plan `docs/superpowers/plans/2026-07-23-msi-installer.md`; commits `da640b8`, `db1af4c`, `332cd2b`). WiX v5 sources in `installer/` (`Package.wxs` + custom checkbox `ConfigDlg.wxs`) build a per-machine x64 MSI carrying the unified `ffinder.exe`, MSVC runtime, and docs, with tick-box options: install service, auto-start at boot, tray at login (HKCU Run), add to PATH, Start-menu shortcut, and launch-tray-on-exit. `package-release.ps1` now builds the MSI by default (existing `-NoMsi` skips it; missing `wix` fails with install guidance), adds it to `SHA256SUMS`, and records `msi=built`. `test-release-packaging.ps1` validates the MSI database (ProductName/Version, all five properties + defaults, both ServiceInstall variants, HKCU Run, PATH Environment, shortcut, Upgrade table) through a child-process validator (`scripts/inspect-msi-database.ps1`) that releases COM handles before cleanup, and skips cleanly when `wix` is absent. CI/release workflows install the WiX tool; docs (admin/user/known-limitations/release-distribution/checklist/README) cover install/uninstall/upgrade and silent `msiexec`. WiX pinned to `5.0.2` because v7 requires the OSMF EULA. A real build produced a verified 3.7 MB MSI; `test-release-packaging.ps1`, `test-scm-smoke.ps1`, and full `verify-rust.ps1` are green. Remaining for the MSI: interactive/silent install/uninstall/upgrade on the clean VM (user-gated), tracked in `docs/24_alpha_release_checklist.md`.

The unified-app-shell implementation on branch `unified-app-shell` has Milestones 1-7 complete and Milestone 8's local parts complete (statuses inline in `docs/superpowers/plans/2026-07-22-unified-app-shell.md`); only the elevated clean-VM smoke remains, and it is user-gated. Milestone 7 (`fdb1cac`): `docs/35_unified_app_shell.md`, ADR 0005, and updates across admin/user/CLI/GUI/troubleshooting/security/limitations/release docs plus both README indexes. Task 8.0 (`6ffb9d9`): the SCM smoke runner's `sc.exe create` now composes a raw command line through a C-runtime argument escaper (survives space-containing paths; functionally tested), and the packaging test asserts the staging tree. A live release-exe end-to-end on this machine exposed that new files waited for the ~5-minute periodic reconcile; fixed in `c89dbc0` by force-reconciling watcher-touched roots on the same tick (pinned by a never-due-schedule test), after which the live run passed: portable service on the default pipe, file searchable within seconds, `ffinder admin shutdown` exit 0 with clean service exit. Fresh `package-release.ps1 -Version 0.5.0-unified -NoMsi` produced the single-binary zip with correct metadata; dry-run smoke evidence recorded under `artifacts/scm-smoke/run-20260722T191511918Z-*`. Full `scripts/verify-rust.ps1` and both script tests green at head. Milestone 3 (`df8cbd1`): `ThreadedFolderWatcherRuntime` nonblocking watcher hosting, `serve_until_stopped_with_tick`, `run_service_host_autonomous` with startup forced reconcile and wall-clock reconciliation, console + SCM roles autonomous; a stop-race (CancelSynchronousIo landing before the worker blocks) was diagnosed from a real workspace-test hang and fixed with exit-confirmation retry plus a regression test in `7ee7130`. Milestone 4 (`8a5abb1`, `3d91ad2`, `7ee7130`): pure tray controller with supervision backoff, session-scoped single-instance guard, Win32 tray shell (hidden window + Shell_NotifyIconW + TrackPopupMenu), HUD-in-tray with hide-on-close, background status probes, portable child spawn/supervision, ShellExecuteW runas elevation helpers, non-elevated `windows_service_is_installed` mode detection. Milestone 5 (`1c45444`): HUD ConnectionState machine with doubling auto-retry backoff, banner, action gating. Milestone 6 (`e573399`): `ServiceStartMode` with `--auto-start` SERVICE_AUTO_START installs, `ffinder admin service install|uninstall|start|stop`, `ffinder admin startup enable|disable|status` over the HKCU Run value with a registry round-trip test. Full `scripts/verify-rust.ps1` green at every milestone commit. Remaining: Milestone 7 docs pass, Milestone 8 packaging + clean-VM smoke (elevated, user-gated), plus deferred Task 8.0 smoke-runner quoting hardening.

Milestones 1 and 2 detail, previously recorded: Milestone 1 (commits `5981373`..`ef6960f`): one `ffinder.exe` binary in new `crates/ffinder-app` dispatching service/tray/gui/admin/CLI roles, old `[[bin]]` targets removed, pipe default unified to `ffinder-service`, packaging + SCM smoke scripts staged for the single binary, SCM install binPath fixed to include the `service` subcommand. Milestone 2 (commits `61fa2ab`..`ae3191e`): IPC protocol v2 with authorized `Shutdown` verb (fail-closed `ShutdownPolicy` — Deny default, RequireOwnerSid portable, RequireAdministrators SCM), interruptible OVERLAPPED pipe accept with `StopSignal` (hardened against faulty and silent clients), real Administrators-membership capture from the impersonation token (`current_process_user_sid`/`current_process_is_admin`, elevation-aware tests), service-host `run_service_host_until_shutdown` wiring for both console and SCM modes (SCM control handler signals the stop event and joins the worker), `ffinder admin shutdown` command, and identification-level SQOS on client pipe connects. Every task went through spec + quality review with fixes applied (serve-loop DoS resilience, stop-interruptible in-flight I/O, elevation-sensitive test); `scripts/verify-rust.ps1` green at every commit. Execution switched from subagent-driven to inline mid-Milestone-2 after the API spend limit interrupted a subagent. Next: Milestone 3 — autonomous service runtime (thread-hosted nonblocking watcher, wall-clock reconciliation, restart recovery).

The unified application shell brainstorm is complete and the design is approved and committed as `docs/superpowers/specs/2026-07-22-unified-app-shell-design.md` (`d085108` on isolated branch `unified-app-shell` from `main`). User-confirmed decisions: full merge into one `ffinder.exe` (CLI verbs unchanged plus `service`/`tray`/`gui`/`admin` role subcommands, `ffinder-gui`/`ffinder-service-host` become lib-only); authorized IPC `Shutdown` verb (protocol v2, impersonated-token checks: BUILTIN\Administrators for installed SCM mode, same-user SID for portable) plus the SCM stop path; portable fallback where the tray spawns and supervises the service as a user process; HUD inside the tray process with hide-on-close. The design also covers pipe-name default unification to `ffinder-service`, an interruptible OVERLAPPED pipe accept with a stop event, a thread-hosted nonblocking watcher adapter to satisfy the fail-closed `Autonomous` gate, wall-clock reconciliation hosting, restart-recovery forced reconciles, hand-rolled Win32 tray FFI, single-instance named mutex, `--auto-start` service install plus HKCU Run tray startup registration, and single-binary packaging. Next: user reviews the spec, then a detailed implementation plan via the writing-plans process before any code.

An isolated `scm-smoke-automation` worktree was created from `main` after main integration. The approved SCM smoke-runner design is documented at `docs/superpowers/specs/2026-07-11-scm-smoke-runner-design.md`. Its implementation now provides `scripts/invoke-scm-smoke.ps1` plus TDD coverage in `scripts/test-scm-smoke.ps1`: default dry-run evidence, strict absolute-path/project-owned-service validation, explicit elevated `-Execute`, pre-existing-service refusal, recorded SCM commands and state polling, and cleanup evidence for services created by the runner. RED evidence covered the missing runner, elevation boundary, and documentation wiring. GREEN/final verification passed `scripts/test-scm-smoke.ps1`, `rtk cargo fmt --all`, `rtk git diff --check`, and `scripts/verify-rust.ps1`. Elevated clean-machine execution remains an unperformed manual release gate.

The completed implementation branch `phase00-01-foundation-usn-scaffold` was fast-forwarded into `main` and pushed to `origin/main` at `2f624a8`. Fresh validation before integration passed `scripts/test-v1-baseline.ps1`, `scripts/test-release-packaging.ps1`, `rtk cargo fmt --all`, `rtk git diff --check`, focused CLI named-pipe/automation tests, and full `scripts/verify-rust.ps1`. The first combined validation command exceeded the command budget while packaging plus the full verifier ran in one shell, but the isolated full verifier and all component checks passed. Continue new work only from an isolated branch based on `main`.

The 2026-07-21 host probe for the remaining elevated SCM gate found VirtualBox 7.2.6 with hardware virtualization available, no existing VMs, no Windows ISO in the repository/download locations checked, approximately 421.5 GiB free on `D:`, and an available packaged `target/stable-msvc/release/ffinder-service-host.exe`. The controller PowerShell is not elevated. Do not create or download a guest image blindly: the next actionable prerequisite is an explicitly supplied Windows ISO/evaluation image (or permission to obtain one) and an elevated host session for VM setup and lifecycle execution.

The supplied `Z:\Downloads\Windows\Win11_EnglishInternational_x64v1.iso` was used to create and install the preserved VirtualBox VM `FFinder-SCM-Smoke-20260721` at `D:\VirtualBox VMs\FFinder-SCM-Smoke-20260721`; it is currently powered off. The VM reached Windows 11 Pro desktop with an elevated automation account. A fresh `0.4.0-vm-smoke` release build was required because the prior July 7 artifact lacked the current runtime. On the clean guest, the fresh service host initially failed with `0xC0000135` (`STATUS_DLL_NOT_FOUND`); after placing the required MSVC runtime DLLs beside the test binary, direct SCM verification passed create, start/RUNNING, stop/STOPPED, and delete. The actual `scripts/invoke-scm-smoke.ps1 -Execute` command did not produce evidence: each guest execution process grew beyond 1 GiB and stalled, including after the runtime dependency was fixed; those runaway guest PowerShell processes were terminated. Breakpoint tracing localized the stall to `Write-SmokeEvidence`/`ConvertTo-Json` after `sc.exe create` failed with exit `1639` when the quoted service command line was passed through Windows PowerShell `Start-Process`. The dry-run path completed inside the guest. The remaining release gate is runner argument/evidence hardening plus packaging the MSVC runtime dependency for clean Windows deployment.

The live V1 baseline capture path is repaired and one named-hardware evidence run is recorded, pushed as `e7d3600`. `scripts/measure-v1-baseline.ps1` now pins the same rustup-resolved `RUSTC`/`RUSTDOC` paths as `verify-rust.ps1`, defaults to an isolated `target/v1-baseline-msvc` Cargo directory, and preserves inline Markdown code literals. RED evidence: the baseline script test caught missing toolchain pins, missing target isolation, and malformed inline-code output. GREEN/final verification: the focused script test passed after each repair; the live capture on ASUS ROG Strix G713QM / Ryzen 9 5900HX / 64 GiB completed with all four deterministic V1 regression gates passing; `rtk cargo fmt --all` and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed. This is evidence only, not a wall-clock or memory release gate.

Remaining-work remediation now has a tested, fail-closed folder runtime startup policy in `ffinder-service-host`, pushed as `ee2773a`. `FolderRuntimeStartupMode` defaults to `Disabled`; `InjectedTickOnly` continues to represent caller-owned bounded test/dev hooks; and `Autonomous` requires configured roots plus a nonblocking watcher, rejecting the synchronous Windows watcher adapter. This records the dedicated future folder-runtime phase as the automatic-start gate without changing foreground or SCM service runtime behavior. RED evidence: `folder_runtime_policy` failed first on missing planner types/functions and then on the missing nonblocking-watcher guard. GREEN/final verification: the focused policy test passed 6 tests; the full `ffinder-service-host` suite passed with one manual elevated SCM smoke ignored; focused clippy, `rtk cargo fmt --all`, `rtk git diff --check`, and `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed.

Remaining-work remediation local evidence scaffolds are implemented and verified. Added `scripts/measure-v1-baseline.ps1` plus `scripts/test-v1-baseline.ps1` for named-hardware V1 baseline capture, with RED evidence from the test failing on the missing script and GREEN/final evidence from the focused script test passing. Added `docs/34_v1_baseline_results.md`, ReFS manual smoke checklist updates, proposed ADR 0004 for shell integration security, security/decision-log references, and `docs/superpowers/plans/v2-capability-promotion-template.md`. Verification passed: focused baseline script test, `rtk cargo fmt --all`, `rtk git diff --check`, and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`. Remaining open work is now intentionally manual/elevated, hardware-dependent, post-smoke service hardening, MSI-deferred by user direction, real-alpha-issue follow-up, or explicit V2 runtime promotion.

Remaining-work remediation Track 3 service-host runtime hosting is implemented and verified. `ffinder-service-host` now depends on `ffinder-daemon`, exposes `FolderRuntimeTickLimits`, `FolderRuntimeTickReport`, and `run_folder_runtime_tick`, and has `run_service_host_request_count_with_folder_runtime` for bounded named-pipe request serving that runs injected watcher and reconciliation scheduler ticks through the same `ServiceCore` IPC request path before serving each request. RED evidence: focused `ffinder-service-host --test folder_runtime_hosting` failed on missing runtime tick APIs, and focused `--test serve service_host_runs_folder_runtime_tick_before_serving_request` failed on missing service-host loop integration. GREEN/final verification passed: focused folder runtime hosting tests passed 2 tests, focused service-host named-pipe runtime test passed, combined focused service-host runtime tests passed 4 tests, full `ffinder-service-host` tests passed with the manual SCM smoke ignored, focused service-host clippy passed after cleanup, `rtk cargo fmt --all` passed, `rtk git diff --check` passed, and full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` passed. This does not yet auto-create the synchronous Windows watcher adapter in long-running service mode; nonblocking/autonomous service policy and live network/removable validation remain manual/future work.

The SCM smoke-evidence runner was implemented and fully locally verified on isolated branch `scm-smoke-automation`, pushed as `b954f4f` plus progress checkpoint `15585ef`, and merged into `main` as `0e87492`. Review identified PATH-based `sc.exe` resolution, incomplete failure cleanup, and missing validation-failure evidence; those were fixed test-first on `scm-smoke-hardening` as `bf1a4d5` and `428deea`. The merged runner defaults to non-mutating dry-run evidence; explicit `-Execute` requires elevation, uses the absolute System32 SCM executable, refuses pre-existing services, records lifecycle commands/polls, stops and verifies cleanup, retries when removal is not observable, and records validation failures. The clean-machine elevated lifecycle run remains unperformed.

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

## Next Action

Implement Task 8 from `docs/superpowers/plans/2026-07-26-next-iteration.md`: operational diagnostics and recovery visibility — privacy-safe structured lifecycle events for service start/stop, IPC denial, watcher failure, reconciliation outcome, and portable child restart; extend the explicit diagnostics export with a health timeline and repair recommendations without auto-collecting logs, search results, or profile data; persist and expose the service-authoritative last-successful-reconcile timestamp per folder root through that timeline rather than inferring it in the GUI; keep repair actions read-only until separately authorized and tested.

Still outstanding from housekeeping: delete the two merged remote branches on `origin` — `scm-smoke-automation` and `phase00-01-foundation-usn-scaffold` (both 0 commits ahead of `main`) — with `git push origin --delete scm-smoke-automation phase00-01-foundation-usn-scaffold`. The local prune is done; this push was blocked by the agent permission classifier and needs a user-run command.

Run the user-gated elevated clean-VM smoke on the preserved `FFinder-SCM-Smoke-20260721` VM using the checklist in `docs/24_alpha_release_checklist.md`, now including the MSI steps: interactive install with all boxes ticked (service auto-start, tray at login, PATH, shortcut, launch-on-exit), silent `msiexec /qn` install with property overrides, major-upgrade N→N+1, and uninstall cleanup — plus the existing unified-shell portable package smoke below. Both the `0.5.0-unified` portable ZIP and MSI are in the scratchpad package output. This is now a release gate rather than a merge gate.

Prior unified-shell smoke items still apply: portable tray/HUD/service lifecycle, file-detection, `ffinder admin service install --auto-start` + reboot auto-start, tray icon interaction, non-elevated shutdown denial (exit 6) plus elevated success, `invoke-scm-smoke.ps1 -Execute`, startup registration round-trip, and uninstall cleanup — record JSON/Markdown evidence under `artifacts/scm-smoke`. After evidence: update Progress/Obsidian with the evidence and close out the release gate. Prior gates unchanged: live network/removable checks, ReFS/hardware evidence, V2 runtime capabilities (the MSI installer is now implemented). Note: mid-implementation the API spend limit interrupted subagent execution; unified-shell Milestones 2.5 onward and the MSI installer were implemented inline with the same TDD and verification discipline.

The merged and hardened SCM smoke runner’s dry-run evidence is verified. The approved fix was implemented and merged as `a8f4a57`: native PowerShell argument passing replaced lossy `Start-Process -ArgumentList`, command output is bounded, Windows PowerShell evidence uses `JavaScriptSerializer`, and portable ZIPs bundle the six required MSVC runtime DLLs. Fresh focused tests, release packaging, full Rust verification, and the exact documented `-Execute` command passed in the preserved Windows 11 VM. A malformed-service-name execute run also produced failed JSON/Markdown evidence without hanging. The VM is preserved and powered off; the nonblocking watcher implementation, live network/removable checks, ReFS/hardware evidence, MSI workflow, shell runtime, and V2 runtime capabilities remain explicitly gated.

## Remaining Work

Remaining work is tracked in `docs/33_remaining_work.md`, with the execution sequence in `docs/superpowers/plans/2026-07-06-remaining-work-remediation.md`. Major buckets are release/service lifecycle, folder fallback runtime validation, V1 hardening, V2 runtime promotion, and manual checks not covered by automated verification.

Phase 10 user-profile foundation, default profile path policy, explicit local CLI profile/file-list commands, explicit GUI profile-file controls, read-only CLI diagnostics collection, read-only repair-plan output, diagnostics bundle with explicit log inclusion, deterministic V1 regression gates, local alpha issue triage scaffolding, bounded regex filename/path query mode, and ReFS USN capability classification are verified and pushed. Phase 10 is implemented with documented deferrals for live ReFS smoke, shell integration/security review, measured hardware latency/memory baselines, real alpha issue-specific regression follow-up, mutating repair workflows, and MSI install/upgrade/uninstall polish.

Phase 11 is complete as a verified model/prototype foundation. Future V2 work remains intentionally deferred: runtime content extraction, HTTP/remote APIs, plugin loading, runtime duplicate hashing, real OS ACL evaluation, migration execution, rebuilt-generation publication, and release claims for ACL-aware correctness.

Phase 08 now has verified folder root config, mutation, persistence, explicit rebuild, watcher-event intake, and forced reconciliation IPC paths. Remaining release-validation work includes production OS watcher hosting, production reconciliation scheduler hosting, production service-host use of the persisted folder-root config path, and live network-share/removable-drive checks.

## Done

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

Deleting the two merged `origin` branches (`scm-smoke-automation`, `phase00-01-foundation-usn-scaffold`) is blocked for the agent by the Claude Code permission classifier; the user must run the delete push. Nothing is at risk — both are fully contained in `main`.

The clean-VM portable/MSI smoke is postponed by user direction as of 2026-07-30 and also remains blocked on an elevated guest session. It is a release gate, not a merge or iteration gate. No source-level blocker is open; `main` is green under full `scripts/verify-rust.ps1`.

The live SCM runner has a current implementation blocker: Windows PowerShell `Start-Process -ArgumentList` is not preserving the quoted `sc.exe create` binPath payload (guest reproduction returned exit `1639`), and failure evidence then stalls during `ConvertTo-Json`. The VM is preserved for rerun after an approved fix; its Guest Additions were not ready after the latest reboot, so no additional guest execution is claimed.

The controller shell is not elevated, so future live NTFS smoke still needs the user's elevated PowerShell when required.

This controller session has only healthy NTFS fixed volumes available, so it cannot perform the required ReFS smoke. Clean-machine SCM lifecycle, actual-service-user network share, and removable-drive checks also require their respective target environments.

Plain `cargo test --workspace` remains unreliable on this machine because PATH resolves `C:\ProgramData\chocolatey\bin\cargo.exe` and `rustc.exe` before rustup shims, and Octave's MinGW `gcc.exe` is used for GNU linking. Use `scripts/verify-rust.ps1` for local verification.

## Deployment

Backed up to `https://github.com/AndriiLavrekha/FFinder`.
