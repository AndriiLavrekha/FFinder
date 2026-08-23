# Next Iteration Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox syntax for tracking.

**Goal:** Improve FFinder's release reliability, service operations, UX, indexing freshness, diagnostics, IPC capacity, and measurable quality without changing the one-executable/session-isolation architecture.

**Architecture:** Extend existing typed IPC/service health and folder-root status rather than creating a second state channel. Keep the service authoritative for index state, the tray/HUD unprivileged, and all privileged lifecycle changes behind the existing elevated admin boundary.

**Tech Stack:** Rust 2024; existing `eframe`/`egui` GUI; Windows named pipes and SCM APIs; PowerShell packaging/smoke scripts.

## Global Constraints

- Ship one primary `ffinder.exe`; service and tray/HUD remain separate processes connected only by local named-pipe IPC.
- Preserve existing CLI command behavior, default pipe segment, protocol negotiation, and fail-closed shutdown authorization.
- Use test-driven development: each behavior test must fail before the minimal implementation is written.
- Use public Windows APIs and original FFinder terminology only.
- Run `scripts/verify-rust.ps1` before claiming a code milestone complete.

---

### Task 1: Record clean-VM release evidence [postponed]

> 2026-07-30: Postponed at the user's direction to keep code iteration moving. It stays a release gate, not a merge gate.

**Files:** `docs/24_alpha_release_checklist.md`, `artifacts/scm-smoke/`, `project-progress/Progress.md`, Obsidian session notes.

- [ ] Run the portable ZIP and MSI checklist on the preserved clean VM from an elevated guest session.
- [ ] Capture JSON/Markdown evidence for install, boot/start, tray/HUD hide-reopen, file create/update, authorized shutdown, restart recovery, upgrade, and uninstall.
- [ ] If a check fails, write a focused regression test before changing the failing implementation.

### Task 2: Make installed-service lifecycle recovery deterministic [complete]

**Files:** `crates/ffinder-service-host/src/lib.rs`, service-host lifecycle/SCM tests, admin guide, release checklist.

- [x] Add focused lifecycle tests for an existing stopped service, a failed start, auto-start registration, and uninstall after a failed start.
- [x] Keep `admin service install` registration-only; make explicit lifecycle commands return structured, actionable failures and leave no partially registered service after a failed registration path. Do not add update/replacement behavior in this task.
- [x] Verify with focused Windows adapter tests and the full Rust verifier.

### Task 3: Complete folder-root management UX [complete]

**Files:** `crates/ffinder-gui/src/lib.rs`, GUI state tests, IPC contract tests, user/admin guides.

- [x] Add failing GUI-state tests for add, remove, forced rebuild, stale/offline display, response correlation, and retryable failure messages.
- [x] Wire existing `FolderRootAdd`, `FolderRootRemove`, `FolderRootRebuild`, and `FolderRoots` IPC requests into the GUI settings surface; do not bypass the service.
- [x] Verify GUI fake-client tests and service-core IPC tests.

### Task 4: Persist user-facing preferences [complete]

**Files:** `crates/user-profile/`, `crates/ffinder-gui/`, profile tests, user guide.

- [x] Define a versioned GUI preference record for HUD visibility-independent state, window geometry, sort/column choices, saved filters, and recent-search settings.
- [x] Add migration/invalid-data tests before wiring load-on-start and atomic save-on-explicit-state-change.
- [x] Do not persist search results, service responses, or credentials.

> Delivered as `4a1b74e`: profile format `FFINDER-USER-PROFILE\t2` with v1 migration, strict decoding, and atomic saves through `atomicwrites`; typed panel/geometry/sort/column/notice preferences applied to both plain-GUI and tray/HUD startup.

### Task 5: Add actionable tray/HUD service-state UX [complete]

**Files:** `crates/ffinder-gui/src/lib.rs`, `crates/ffinder-app/src/tray.rs`, tray/GUI tests, user guide.

> 2026-07-30 design decision: model this in two layers rather than one flat enum. Stale and offline are per-root facts, so folding them into `ConnectionState` would report a healthy connection as degraded whenever any single root is offline. `ConnectionState` therefore covers the connection-scoped states only (`Connecting`, `Starting`, `Connected`, `Rebuilding`, `ShuttingDown`, `Disconnected`, `PermissionDenied`), and a derived per-root advisory carries stale/offline with its own safe next action. Both layers are derived from the existing `ServiceHealth`, `FolderRootStatus`, and `IpcErrorCode` values; no new protocol.

- [x] Add tests first for distinct connection states: connecting, starting, rebuilding, shutting down, disconnected, and permission denied, plus per-root stale and offline advisories.
- [x] Derive the states from existing `ServiceHealth`, `FolderRootStatus`, IPC error codes, and tray supervision events; do not add a duplicate service-status protocol.
- [x] Display each state with its safe next action and disable operations that cannot succeed.

> Delivered on `main`. `ConnectionState` gained `Starting` and `PermissionDenied` with a `next_action()` per state; `ServiceHealth::Starting` no longer collapses into `Connected`, and `IpcErrorCode::PermissionDenied` no longer flattens into `GuiServiceIssue::Transport`. Per-root `GuiRootAdvisory`/`GuiRootAdvisoryKind` carry stale/offline with their own next action, so a healthy connection with one offline root stays `Connected`. Tray `ServiceState` gained `Starting` and `PermissionDenied`, both of which withhold lifecycle menu commands that cannot succeed, and `Starting` deliberately does not reset the restart backoff. Wiring the UI exposed a defect in the first cut: `PermissionDenied` disables actions, so auto-retry polled a refusing service every second; a regression test pinned it and denials now share the doubling backoff capped at 30s. Full `scripts/verify-rust.ps1` green — 424 tests, 0 failures.

### Task 6: Finish keyboard-first HUD actions [complete]

**Files:** `crates/ffinder-gui/src/lib.rs`, GUI tests, user guide.

- [x] Add tests for keyboard result selection, enter-to-open, open-containing-folder, copy-path, focus restoration, and HUD reopen after hide.
- [x] Implement actions through original Win32/shell boundaries with error feedback; preserve the close-to-hide behavior.

> Delivered on `main`. Selection state lives in `FFinderGuiState` (`selected_result`, next/previous with clamping rather than wrapping, cleared on a new search, retained across paging). A `GuiShell` trait abstracts the Explorer/clipboard boundary so selection and error feedback are testable against a fake shell; `PlatformGuiShell` is the real implementation and the row buttons now select-then-activate through the same path as the keyboard. Bindings: arrows move, `Enter` opens, `Ctrl+Enter` reveals, `Ctrl+C` copies, with activating keys suppressed while the search box has focus so `Enter` there still searches. `on_hud_shown`/`take_search_focus_request` restore caret focus once per reopen while results and highlight persist. Writing the sort test caught a real defect: `apply_sort` reordered rows while the highlight stayed on its old index, so sorting silently moved the selection to a different file — the highlight now follows the selected path. Full `scripts/verify-rust.ps1` green — 436 tests, 0 failures.

### Task 7: Batch watcher changes with safe reconciliation fallback [complete]

**Files:** `crates/daemon/`, `crates/ffinder-service-host/`, watcher/runtime tests, known limitations.

- [x] Add red tests that coalesce duplicate watcher events per root and force full reconciliation on overflow, watcher errors, rename ambiguity, or missed-event recovery.
- [x] Add targeted create/remove/rename update handling only when the affected path can be validated against the configured root; otherwise retain full-root reconciliation.
- [x] Preserve startup forced reconciliation and offline-root backoff.

> Delivered on `main`. `coalesce_folder_watch_events` is a pure function over a poll's events plus the configured root paths, returning one `RootWatchOutcome` per root in first-seen order: `Targeted` with changes deduplicated by kind and path, or `FullReconcile` with a `FullReconcileReason`. Escalation is per root and never leaks across roots — `Overflow`, `Offline`, `Online`, `RenameAmbiguity` (Windows reports a rename's old and new name under one action kind, so the pair is unresolvable from the stream), `PathOutsideRoot`, `UnknownRoot`, `MissedEvents`. `dispatch_folder_watcher_poll_once` now routes through it, so a 25-event burst on one path costs one service request instead of 25. Reasons map back onto the existing watch-event vocabulary (`Overflow` is already the service's "reconciliation required" signal), so no second status protocol was added. `ServiceCore::folder_root_paths` was added for path validation. Behavior change: an over-limit poll previously returned `EventLimitExceeded` and left affected roots marked `Fresh` — claiming a freshness the service could not back up after dropping events — and now marks each affected root stale for rescan; a zero limit is still a configuration error. Startup forced reconciliation and offline-root backoff are untouched. Full `scripts/verify-rust.ps1` green — 450 tests, 0 failures.

### Task 8: Improve operational diagnostics and recovery visibility

**Files:** diagnostics/profile crates, service/tray runtime, diagnostics tests, troubleshooting/security docs.

> Completed 2026-08-08. The whole-feature review fixes are in `ok46d2919` plus manual portable-restart race regression `14caff0`: diagnostic registry I/O is best-effort, portable restart notifications wait for the old child to exit, replacement spawn, and a successful reachability probe, `PortableChildRestarted` returns only a fixed acknowledgement, rejected non-forced reconciles produce no failure event, and root removal clears its authoritative reconcile timestamp. Focused MSVC RED/GREEN evidence, full `scripts/verify-rust.ps1`, formatting, whitespace verification, and a final review passed. The clean-VM portable/MSI smoke remains a release gate.

- [x] Add privacy-safe structured lifecycle events for service start/stop, IPC denial, watcher failure, reconciliation outcome, and portable child restart.
- [x] Extend explicit diagnostics export with a health timeline and repair recommendations; do not auto-collect logs, search results, or profile data.
- [x] Persist and expose the service-authoritative last-successful-reconcile timestamp for each folder root through that health timeline; do not infer it in the GUI.
- [x] Keep repair actions read-only until separately authorized and tested.

#### Prioritized execution backlog (2026-08-01)

The following breakdown is the canonical next-ten work list. Items 1–7 deliver
Task 8; items 8–9 deliver Task 9; item 10 delivers Task 10. Task 1's clean-VM
smoke remains a postponed release gate and is not displaced by this list.

- [x] 1. Add a privacy-safe structured event for service start and stop.
- [x] 2. Add a privacy-safe structured event for IPC authorization denial.
- [x] 3. Add privacy-safe structured events for watcher failure and reconciliation outcome.
- [x] 4. Add a privacy-safe structured event for portable child restart.
- [x] 5. Persist the service-authoritative last-successful-reconcile timestamp for every folder root.
- [x] 6. Export the health timeline and read-only repair recommendations explicitly, without logs, search results, or profile data.
- [x] 7. Verify that every diagnostic repair action remains read-only unless separately authorized and tested.
- [x] 8. Add bounded concurrent local IPC serving with a worker/connection limit and an overload response.
- [x] 9. Cover concurrent GUI/CLI requests, slow or malformed clients, cancellation, authorized shutdown, and service-stop races.
- [x] 10. Record named-hardware baseline evidence with explicit measured, failed, and skipped states; keep deterministic gates separate from performance thresholds and document the ReFS, network-share, removable-root, and large-folder gaps.

### Task 9: Provide bounded concurrent local IPC serving [complete]

**Files:** `crates/ipc/`, `crates/ffinder-service-host/`, named-pipe transport tests, security model.

- [x] Introduce a bounded worker/connection limit and overload response while preserving request-size limits, cancellation, client identity capture, and shutdown interruption.
- [x] Add transport tests for simultaneous GUI/CLI requests, slow/malformed clients, cancellation, authorized shutdown, and service-stop races.
- [x] Do not add remote transport or relax local pipe ACLs.

### Task 10: Establish reproducible quality baselines [complete]

**Files:** benchmark/measurement scripts, `docs/34_v1_baseline_results.md`, release checklist, known limitations.

- [x] Capture and retain named-hardware evidence for startup, query latency, memory, indexing, and reconciliation; preserve unavailable phases as explicit failed or skipped records.
- [x] Record the deterministic gates only alongside the capture evidence, keep performance thresholds provisional, and document ReFS, network-share, removable-root, and large-folder smoke matrix gaps explicitly.

> Task 4 closeout, 2026-08-23: `artifacts/v1-baseline/2026-08-23/` contains the named ASUS ROG Strix G713QM / Ryzen 9 5900HX JSON and Markdown evidence. All four deterministic gates passed. Startup and query each recorded an explicit exit-3 `service_unavailable` failed observation with zero timing samples because no FFinder service was running; memory recorded a provisional 8.562 MiB peak across 67 samples; indexing and reconciliation are explicitly skipped with `sample_count: 0` because no measurement probe was supplied. The Markdown renders `failed_observation.exit_code` and stderr explicitly, including `service_unavailable`. Closeout verification used `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\\scripts\\test-v1-baseline.ps1`, `rtk cargo fmt --all -- --check`, `rtk git diff --check`, and `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\\scripts\\verify-rust.ps1`: all exited 0; the stable-MSVC verifier reported 82 result suites, 535 passed, 0 failed, and 6 ignored. These records establish capture mechanics and state visibility only, not release thresholds or coverage of the manual matrix.

## Execution Order

Task 1 is an external release gate, postponed as of 2026-07-30. Tasks 2–10 are complete. Before release, rerun Task 1 after code changes that affect lifecycle, tray, watcher, or packaging behavior; separately collect successful service-backed startup/query observations, explicit workload-probe indexing/reconciliation observations, and the ReFS, network-share, removable-root, and large-folder manual matrix before proposing performance thresholds.
