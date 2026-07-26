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

### Task 1: Record clean-VM release evidence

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

### Task 4: Persist user-facing preferences

**Files:** `crates/user-profile/`, `crates/ffinder-gui/`, profile tests, user guide.

- [ ] Define a versioned GUI preference record for HUD visibility-independent state, window geometry, sort/column choices, saved filters, and recent-search settings.
- [ ] Add migration/invalid-data tests before wiring load-on-start and atomic save-on-explicit-state-change.
- [ ] Do not persist search results, service responses, or credentials.

### Task 5: Add actionable tray/HUD service-state UX

**Files:** `crates/ffinder-gui/src/lib.rs`, `crates/ffinder-app/src/tray.rs`, tray/GUI tests, user guide.

- [ ] Add tests first for distinct connection states: connecting, starting, rebuilding, stale root, offline root, permission denied, shutting down, and disconnected.
- [ ] Derive the states from existing `ServiceHealth`, `FolderRootStatus`, IPC error codes, and tray supervision events; do not add a duplicate service-status protocol.
- [ ] Display each state with its safe next action and disable operations that cannot succeed.

### Task 6: Finish keyboard-first HUD actions

**Files:** `crates/ffinder-gui/src/lib.rs`, GUI tests, user guide.

- [ ] Add tests for keyboard result selection, enter-to-open, open-containing-folder, copy-path, focus restoration, and HUD reopen after hide.
- [ ] Implement actions through original Win32/shell boundaries with error feedback; preserve the close-to-hide behavior.

### Task 7: Batch watcher changes with safe reconciliation fallback

**Files:** `crates/daemon/`, `crates/ffinder-service-host/`, watcher/runtime tests, known limitations.

- [ ] Add red tests that coalesce duplicate watcher events per root and force full reconciliation on overflow, watcher errors, rename ambiguity, or missed-event recovery.
- [ ] Add targeted create/remove/rename update handling only when the affected path can be validated against the configured root; otherwise retain full-root reconciliation.
- [ ] Preserve startup forced reconciliation and offline-root backoff.

### Task 8: Improve operational diagnostics and recovery visibility

**Files:** diagnostics/profile crates, service/tray runtime, diagnostics tests, troubleshooting/security docs.

- [ ] Add privacy-safe structured lifecycle events for service start/stop, IPC denial, watcher failure, reconciliation outcome, and portable child restart.
- [ ] Extend explicit diagnostics export with a health timeline and repair recommendations; do not auto-collect logs, search results, or profile data.
- [ ] Persist and expose the service-authoritative last-successful-reconcile timestamp for each folder root through that health timeline; do not infer it in the GUI.
- [ ] Keep repair actions read-only until separately authorized and tested.

### Task 9: Provide bounded concurrent local IPC serving

**Files:** `crates/ipc/`, `crates/ffinder-service-host/`, named-pipe transport tests, security model.

- [ ] Introduce a bounded worker/connection limit and overload response while preserving request-size limits, cancellation, client identity capture, and shutdown interruption.
- [ ] Add transport tests for simultaneous GUI/CLI requests, slow/malformed clients, cancellation, authorized shutdown, and service-stop races.
- [ ] Do not add remote transport or relax local pipe ACLs.

### Task 10: Establish reproducible quality baselines

**Files:** benchmark/measurement scripts, `docs/34_v1_baseline_results.md`, release checklist, known limitations.

- [ ] Measure startup, query latency, memory, indexing, and reconciliation on named representative hardware and retain raw evidence.
- [ ] Add deterministic gates only after baselines are recorded; document ReFS, network-share, removable-root, and large-folder smoke matrix gaps explicitly.

## Execution Order

Task 1 is an external release gate. Execute Tasks 2–10 in order while it awaits an elevated clean-VM session; rerun Task 1 after code changes that affect lifecycle, tray, watcher, or packaging behavior.
