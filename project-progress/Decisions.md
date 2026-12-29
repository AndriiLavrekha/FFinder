---
project: FFinder
updated: 2026-12-28
---

# Decisions

## 2026-12-28 File tools proposal

The user requested an independent review after the full design and plan exist and before implementation. The [proposed design](../docs/superpowers/specs/2026-12-28-file-tools-design.md) keeps the shared action palette in the interactive app and leaves the existing service responsible for metadata. The [milestones](../docs/superpowers/plans/2026-12-28-file-tools.md) describe sequencing, not scheduled releases.

## 2026-12-26 Local verification only

The user requested disabling GitHub CI for now. Both the CI and Release Artifacts workflows run automated checks, so Actions is off for the public FFinder repository. Keep the workflow files available for future reactivation. Continue testing locally.

## 2026-12-26 Version 0.7.0

The user approved one release with independent workstreams, separate opt-in histories for seven days of observed file changes and 30 days of size measurements, an optional Explorer command and user-reviewed cleanup. See [the design](../docs/superpowers/specs/2026-12-26-ffinder-0.7.0-design.md).

## 2026-12-26 Windows startup

Use the existing per-user sign-in registration from Settings. The installed copy keeps Windows Installer ownership, the portable copy uses its own command, and existing quiet startup stays quiet. See [ADR 0005](../docs/adr/0005-tray-session-and-shutdown-boundary.md#2026-12-26-windows-sign-in).

## 2026-06-30: Initialize Project Progress

Use `project-progress/` as the project-local source of progress state for this multi-step documentation task.

## 2026-06-30: Documentation-Only Scope

The implementation phase guide will create planning artifacts and cross-references only. It will not implement Rust features or change the workspace crates.

## 2026-06-30: First Phase 01 Slice Avoids Unsafe Code

Start Phase 01 with safe Rust scaffolding for USN record parsing and parent/name path reconstruction only. Do not add Windows API calls or unsafe Rust until the Windows API sequence is documented and an unsafe-boundary ADR is accepted.

## 2026-06-30: Project-Owned Rust Verification Path

Use `scripts/verify-rust.ps1` for local verification on machines where PATH resolves non-rustup Rust or MinGW tools first. The script pins rustup stable `RUSTC`, `RUSTDOC`, and a stable target directory without changing machine-global PATH.

## 2026-06-30: Phase 01 Windows Filesystem API Boundary

Use the accepted drive-letter NTFS POC sequence in `docs/implementation-phases/01-windows-api-sequence.md`, governed by `docs/adr/0001-windows-filesystem-api-boundary.md`. Keep raw Windows handles, raw buffers, and unsafe FFI inside the boundary; return project-owned safe values to the CLI and parent/name table. Leave USN_RECORD_V3 parser scope as the next open implementation decision.

## 2026-06-30: MVP USN Parser Versions

Support `USN_RECORD_V2` and `USN_RECORD_V3` in the safe parser scaffold before the live POC. Model V3 `FILE_ID_128` values with a neutral 16-byte file-key variant. Defer `USN_RECORD_V4` until range-tracking behavior is deliberately tested.

## 2026-06-30: Discovery and Filesystem Detection Slice Boundary

Implement the next Phase 01 Windows API slice as drive-letter root discovery, drive-type classification, and filesystem metadata detection only. Use `GetLogicalDriveStringsW`, `GetDriveTypeW`, and `GetVolumeInformationW` inside a narrow Windows-only boundary that returns owned project types. Defer volume handles, `DeviceIoControl`, and all USN journal query/enumeration control codes to the next slice.

## 2026-06-30: Read-Only Journal Query Slice Boundary

Implement the next Phase 01 Windows API slice as `DriveRoot` to `\\.\X:` path conversion, read-only `CreateFileW` volume-handle opening with RAII close, and `DeviceIoControl(FSCTL_QUERY_USN_JOURNAL)` metadata query only. Do not implement `FSCTL_ENUM_USN_DATA` or raw record enumeration in this slice.

## 2026-07-01: Bounded USN Enumeration Batch Boundary

Implement the next Phase 01 enumeration slice as one bounded `FSCTL_ENUM_USN_DATA` batch call plus a pure owned response walker. Initial options use `StartFileReferenceNumber = 0`, `LowUsn = 0`, and `HighUsn = UsnJournalMetadata::snapshot_high_usn()`. Return owned continuation and parsed `UsnRecord` values; leave CLI wiring, repeated streaming loops, and parent/name table integration for the next slice.

## 2026-07-02: Items Segment Stores Durable Identity Rows Only

Keep the Items segment separate from metadata rows. Encode only dense `ItemId` plus `FileIdentity` (`VolumeId` and `FileKey`) in `ItemRecord`; keep names, parentage, kind, lifecycle, size, and attributes in metadata rows. Validate dense item ids and duplicate file identities during item-row encode/decode so future disk-backed loaders can reject ambiguous identity mappings before rebuilding higher-level indexes.

## 2026-07-02: Snapshot Generation Publish Boundary

Add filesystem writes only at `ffinder-index-store::SnapshotStore`. A publish validates the in-memory manifest against borrowed encoded segment bytes first, rejects unsafe logical segment names, writes exact segment byte buffers into a unique staging directory under the same `snapshots` parent, and renames that directory to deterministic `generation-<generation>`. Existing final generation directories are never removed or overwritten. Manifest pointer files, WAL/checkpoint files, recovery loading, daemon/service, live replay, GUI, and Windows API coupling remain deferred.

## 2026-07-02: Current Snapshot Pointer File Boundary

Store the current snapshot generation pointer at `snapshots/current` as project-owned text with exact format `generation=<n>\n`. Publishing requires the target `generation-<n>` directory to exist and writes a same-directory temp pointer before replacing `current`. Strict parsing rejects missing prefix, empty value, invalid or zero generation values, missing final newline, and trailing content. WAL/checkpoint files, recovery loading beyond reading the pointer value, platform-specific atomic replace APIs, and fsync/durable flush semantics remain deferred.

## 2026-07-04: Phase 08 Folder Fallback Foundation Boundary

Represent search result provenance explicitly with `SearchResultSource` values (`unknown`, `volume`, `folder_root`) and expose configured folder roots through IPC status-style listing before adding persistent root mutation commands. The first folder fallback scanner is a project-owned recursive scan boundary with validated rules, cancellation checks, offline/stale state reporting, and source-tagged documents. Watcher hosting, root add/remove persistence, reconciliation with the live service index, network-share manual checks, and root rebuild workflows remain deferred.

## 2026-07-04: Phase 09 Portable Release Checkpoint

Implement Phase 09 first as a repeatable portable ZIP packaging path with checksums, release metadata, release workflow scaffolding, release docs, and issue templates. Do not pretend MSI install/upgrade/uninstall behavior exists before a production Windows service executable and installer project exist. The packaging script labels unsigned artifacts and `msi=not-built` explicitly.

## 2026-07-06: Phase 10 Local Alpha Issue Triage

Implement alpha issue triage first as a local crate plus `ffinder alpha-triage summarize`, not as a remote issue-tracker integration. This provides a tested V1 blocker rule without adding external service dependencies, credentials, or automatic regression-test generation.

## 2026-07-06: Phase 10 Bounded Regex Query Mode

Implement regex mode first as an explicit `regex:<pattern>` query-engine predicate over normalized filename/path metadata. Cap patterns at 128 bytes, validate syntax during parsing, reuse existing cancellation checks, cache compiled regexes per evaluation, and gate it with deterministic operation-count tests before considering richer field-specific regex or content search.

## 2026-07-06: Phase 10 ReFS Capability Classification

Implement ReFS hardening first as filesystem/USN capability classification, not live ReFS enumeration. Fixed NTFS volumes with `FILE_SUPPORTS_USN_JOURNAL` map to `Ntfs64`; fixed ReFS volumes with the same documented flag map to `Refs128`; ReFS without USN support is rejected before journal work.

## 2026-07-06: Phase 10 Explicit Diagnostics Log Inclusion

Extend diagnostics bundles with explicit `--include-log <file>` inputs only, capped at 1 MiB per file and copied under sanitized names. Do not discover logs automatically, include search results/profile data, enable telemetry, or perform repair behavior in this slice.

## 2026-07-06: Phase 10 Read-Only Diagnostics Repair Plan

Implement repair support first as `ffinder diagnostics repair-plan`, a read-only recommendation command over existing `Status` and `FolderRoots` IPC contracts. Do not send rebuild, scan, repair, or mutation requests from this slice; mutating repair workflows remain deferred until each action has a separately authorized and tested service contract.

## 2026-07-06: Phase 10 Deterministic V1 Regression Gate

Close the local Phase 10 regression-suite scope with `crates/v1-regression` and `ffinder v1-regression check`. The gate combines deterministic query and regex operation-count budgets with profile/file-list format roundtrips. Wall-clock latency, memory baselines, live filesystem/ReFS smoke, shell integration, mutating repair workflows, and MSI install/upgrade/uninstall polish remain explicit deferrals rather than hidden acceptance claims.

## 2026-07-06: Phase 11 Advanced Capability Gate Foundation

Start Phase 11 with a project-owned capability gate model in `crates/v2-advanced`, not runtime advanced indexing. Every advanced capability is default-disabled, requires explicit opt-in, requires security review, and starts with missing threat-model status. Property, content, and hash namespaces are modeled separately from the V1 filename/path core before any extractor, HTTP API, plugin, duplicate hashing, or ACL-aware runtime work is enabled.

## 2026-07-06: Phase 11 Sandboxed Extractor Worker Policy

Model the extractor worker boundary before any runtime launch. The Phase 11 default policy is out-of-process only, caps files at 16 MiB, uses a 2,000 ms timeout, budgets 128 MiB memory, disallows archive nesting with depth 0, and allows only `txt`, `md`, and `log` extensions. Policy decisions are model-only and never start extractor work.

## 2026-07-06: Phase 11 Extraction Queue Model

Model extractor queue behavior as pure state before adding a runtime. The queue supports bounded queued capacity, bounded in-flight dispatch, `queue_full` backpressure, queued cancellation, running cancellation requests, isolated failure recording, and capacity release after completion/failure. It does not spawn workers, read content, hash files, or schedule OS work.

## 2026-07-06: Phase 11 Duplicate Hashing Queue Model

Model duplicate hashing as pure queue and digest-group state before adding runtime hashing. The queue rejects oversized candidates, enforces queued-byte budgets, throttles dispatch by explicit byte budget and in-flight limits, supports queued/running cancellation, isolates failures, and groups duplicate candidates only from caller-supplied completed digests. It does not open files, read bytes, compute digests, or schedule background work.

## 2026-07-06: Phase 11 Local API Policy Model

Model local HTTP API security gates before adding a server runtime. The default policy is loopback-only, rejects remote bind hosts, requires authentication, caps requests at 1 MiB, rate-limits at 60 requests/minute, and never starts a server from policy evaluation.

## 2026-07-06: Phase 11 Plugin SDK Policy Model

Model plugin SDK acceptance before adding any loader/runtime. Plugins are disabled by default; prototype allowance requires SDK version 1, a signed manifest, reviewed manifest status, and read-only capabilities only. Mutating index and remote-network capabilities are rejected, and policy decisions never load plugin code.

## 2026-07-06: Phase 11 ACL Prototype Policy Model

Model ACL-aware filtering as fail-closed authorization over caller-supplied snapshots only. Explicit allow permits, explicit deny rejects, unknown identities reject, and missing ACL state rejects. This boundary does not query Windows ACLs and does not claim ACL-aware correctness.

## 2026-07-06: Phase 11 Advanced Index Migration Planning Model

Model optional advanced-index migration and rebuild decisions before any runtime migration execution. Matching schema versions reuse the existing advanced index, known contiguous steps produce a migration plan, and missing steps, opt-in changes, downgrades, or invalid steps require rebuild-only decisions. The planner does not read/write indexes, execute migrations, or publish rebuilt generations.

## 2026-07-06: Phase 11 Admin Policy Surface Model

Model admin-facing summaries over existing advanced capability gates before any settings UI or service mutation exists. The surface evaluates per-capability opt-in state, reports blocked/prototype-allowed capabilities and stable reasons, and never enables runtime behavior.

## 2026-07-06: Phase 11 Prototype/Foundation Closeout

Close Phase 11 as an isolated prototype/model foundation. No V2 capability is promoted to release runtime behavior in this phase; future work must use dedicated plans with threat models, service authorization, persistence/migration execution tests where needed, and release-specific acceptance criteria.

## 2026-07-06: Phase 08 Folder Root Config Store Model

Model persistent folder-root configuration before wiring service or CLI mutation commands. Use a project-owned dependency-free `ffinder-folder-roots-v1` text format with duplicate-id rejection, explicit remove/list semantics, and malformed-record errors. Watcher hosting, reconciliation, IPC mutation, and rebuild workflows remain separate tested boundaries.

## 2026-07-06: Phase 08 Folder Root Mutation IPC Contracts

Wire folder-root add/remove through the service IPC boundary before durable service-host config integration. The CLI must negotiate IPC and send `FolderRootAdd`/`FolderRootRemove`; it must not edit the config store directly. The current service-core behavior is in-memory and marks added roots stale with `configured; scan required`; scanning, persistence, watcher hosting, reconciliation, and rebuild/rescan execution remain separate tested boundaries.

## 2026-07-06: Phase 08 Folder Root Service Config Persistence

Use the existing project-owned folder-root config text model as the service-core persistence source for add/remove IPC mutations. `ServiceCore::with_folder_root_config_file` owns loading and writing the config file; clients continue to mutate only through IPC. Persisted roots still load as stale, and scan/rebuild execution, watcher hosting, reconciliation, and production service-host lifecycle wiring remain separate work.

## 2026-07-06: Phase 08 Folder Root Rebuild IPC Path

Make folder-root rescan an explicit forced service IPC action rather than implicit work during add/remove. `ffinder folders rebuild <id> --force` sends `FolderRootRebuild`; `ServiceCore` scans that configured root into the service search generation and returns generation/indexed-entry counts. Rebuilt roots remain stale until watcher hosting and reconciliation can prove freshness.

## 2026-07-06: Phase 08 Watcher/Reconciliation Contracts

Implement watcher integration as service-side IPC contracts before production OS watcher hosting. `FolderRootWatchEvent` marks roots stale/offline without changing indexed rows; `FolderRootReconcile` is the forced reconciliation action a scheduler can call to rescan one configured root and replace that root's rows. Production watcher process hosting, scheduler hosting, and live network/removable validation remain separate release-validation work.
