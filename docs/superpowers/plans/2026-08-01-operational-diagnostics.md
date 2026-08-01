# Operational Diagnostics Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Persist and explicitly export a privacy-safe, service-authoritative health timeline that explains recovery without adding telemetry or mutating repair actions.

**Architecture:** A new dependency-free `ffinder-diagnostics` crate owns the versioned bounded timeline model and atomic store. `ServiceCore` owns the recorder and exposes only typed timeline IPC; the service host records lifecycle boundaries and the portable tray submits only a fixed child-restart notification. CLI diagnostics explicitly fetches and renders timeline state, while repair plans remain data-only recommendations.

**Tech Stack:** Rust 2024, standard-library filesystem persistence, existing typed IPC codec and named-pipe transport, PowerShell `scripts/verify-rust.ps1`.

## Global Constraints

- Retain only the newest 256 diagnostic events in a service-owned persisted store.
- Timeline entries contain only timestamp, fixed event kind, safe subject, and project-owned reason code; never paths, queries/results, profile data, client SIDs, raw OS errors, command lines, or logs.
- Service timestamps per-root reconciliation only after successful reconciliation; GUI/CLI must not infer it.
- Diagnostics collection and bundles remain explicit; logs stay explicit opt-in and repair actions remain read-only.
- Preserve local named-pipe ACLs, identity capture, request-size/cancellation behavior, protocol negotiation, and shutdown authorization.
- Use TDD: run each new behavior test red before its minimal implementation, then green.
- Run `scripts/verify-rust.ps1` before claiming the feature complete.

---

### Task 1: Create the bounded persistent diagnostics model [complete]

**Files:**
- Create: `crates/diagnostics/Cargo.toml`
- Create: `crates/diagnostics/src/lib.rs`
- Create: `crates/diagnostics/tests/timeline_store.rs`
- Modify: `Cargo.toml`

**Interfaces:**
- Produces `DiagnosticEventKind`, `DiagnosticSubject`, `DiagnosticReason`, `DiagnosticEvent`, `HealthTimeline`, and `HealthTimelineStore`.
- `HealthTimeline::record(event)` retains the most recent 256 events.
- `HealthTimeline::mark_reconcile_succeeded(root_id, timestamp_ms)` records the authoritative timestamp and a successful reconciliation event.
- `HealthTimelineStore::load(path)` and `save_atomic(path, timeline)` use the versioned `FFINDER-HEALTH-TIMELINE\t1` format.
- A service-private `DiagnosticRootRegistry` maps configured root IDs to assigned numeric `DiagnosticRootId` values; it is never part of timeline export.

- [x] **Step 1: Write failing model/store tests**

```rust
#[test]
fn timeline_evicts_oldest_event_after_256_entries() {
    let mut timeline = HealthTimeline::new();
    for timestamp_ms in 0..=256 {
        timeline.record(DiagnosticEvent::service_started(timestamp_ms));
    }
    assert_eq!(timeline.events().len(), 256);
    assert_eq!(timeline.events()[0].timestamp_ms(), 1);
}

#[test]
fn restart_load_preserves_events_and_successful_root_timestamp() {
    let path = temp_path("timeline");
    let mut timeline = HealthTimeline::new();
    timeline.mark_reconcile_succeeded("docs", 42);
    HealthTimelineStore::save_atomic(&path, &timeline).unwrap();
    let restored = HealthTimelineStore::load(&path).unwrap();
    assert_eq!(restored.last_successful_reconcile_ms("docs"), Some(42));
}
```

- [x] **Step 2: Run tests red**

Run: `rtk cargo test -p ffinder-diagnostics --test timeline_store`

Expected: FAIL because `ffinder-diagnostics` and the stated types do not exist.

- [x] **Step 3: Implement the minimal model and atomic store**

```rust
pub const MAX_HEALTH_EVENTS: usize = 256;

pub struct HealthTimeline { events: Vec<DiagnosticEvent>, successful_reconciles: BTreeMap<String, u64> }

impl HealthTimeline {
    pub fn record(&mut self, event: DiagnosticEvent) {
        self.events.push(event);
        let overflow = self.events.len().saturating_sub(MAX_HEALTH_EVENTS);
        self.events.drain(..overflow);
    }
}
```

Use strict decode and a temporary sibling file followed by platform-safe replacement. Treat a missing file as `HealthTimeline::new()`; return malformed/unreadable-store errors to the host boundary so it can continue with an empty in-memory timeline.

- [x] **Step 4: Run model/store tests green**

Run: `rtk cargo test -p ffinder-diagnostics --test timeline_store`

Expected: PASS.

- [x] **Step 5: Commit the model/store slice**

```powershell
git add Cargo.toml crates/diagnostics
git commit -m "feat: add persistent health timeline model"
```

### Task 2: Add typed diagnostics IPC and authoritative service recording [complete]

**Files:**
- Modify: `crates/ipc/Cargo.toml`
- Modify: `crates/ipc/src/lib.rs`
- Modify: `crates/ipc/tests/protocol.rs`
- Modify: `crates/ipc/tests/service_core.rs`
- Modify: `crates/daemon/Cargo.toml`
- Modify: `crates/daemon/src/lib.rs`
- Modify: `crates/daemon/tests/folder_watch_runtime.rs`

**Interfaces:**
- Consumes `ffinder_diagnostics::{HealthTimeline, DiagnosticEvent}`.
- Adds `IpcRequest::DiagnosticsTimeline` and `IpcRequest::PortableChildRestarted`.
- Adds `IpcResponse::DiagnosticsTimeline { timeline: HealthTimeline }`.
- Adds `ServiceCore::record_service_started(timestamp_ms)`, `record_service_stopped(timestamp_ms)`, and `record_watcher_failure(root_id, reason, timestamp_ms)`.
- `ServiceCore::handle_folder_root_reconcile` records outcome and updates the root timestamp only on success.
- `ServiceCore` resolves configured root IDs through a service-private `DiagnosticRootRegistry`; timeline IPC contains only numeric diagnostic IDs.

- [x] **Step 1: Write failing IPC and service-core tests**

```rust
#[test]
fn diagnostics_timeline_roundtrips_without_private_fields() {
    let envelope = IpcEnvelope::request(9, IpcRequest::DiagnosticsTimeline);
    assert_eq!(IpcEnvelope::decode(&envelope.encode()).unwrap(), envelope);
}

#[test]
fn successful_reconcile_updates_authoritative_timestamp_but_failed_reconcile_does_not() {
    let service = service_with_test_timeline();
    service.handle_request(IpcRequest::FolderRootReconcile { id: "docs".into(), force: true });
    assert_eq!(service.diagnostics_timeline().last_successful_reconcile_ms("docs"), Some(TEST_NOW));
}
```

- [x] **Step 2: Run tests red**

Run: `rtk cargo test -p ffinder-ipc --test protocol --test service_core`

Expected: FAIL because the request/response variants and recorder APIs do not exist.

- [x] **Step 3: Implement protocol v3 and recorder integration**

```rust
pub enum IpcRequest { /* existing variants */, DiagnosticsTimeline, PortableChildRestarted }
pub enum IpcResponse { /* existing variants */, DiagnosticsTimeline { timeline: HealthTimeline } }
```

Increment `CURRENT_PROTOCOL_VERSION` once, encode/decode every nested diagnostics type with fixed tags, and preserve fail-closed handling of unknown tags. Make `PortableChildRestarted` record a fixed event only; it accepts no caller-provided text, path, or identity. Record an IPC-denial event on the existing refusal branch without including the captured client identity. Add a strictly persisted private root-ID registry with stable assignments across restart; do not add configured root strings to the timeline model or timeline IPC.

- [x] **Step 4: Run IPC/daemon tests green**

Run: `rtk cargo test -p ffinder-ipc --test protocol --test service_core; rtk cargo test -p ffinder-daemon --test folder_watch_runtime`

Expected: PASS.

- [x] **Step 5: Commit the IPC/service slice**

```powershell
git add crates/ipc crates/daemon
git commit -m "feat: record service diagnostics through IPC"
```

### Task 3: Persist service-host lifecycle diagnostics and notify from portable tray [complete]

**Files:**
- Modify: `crates/ffinder-service-host/Cargo.toml`
- Modify: `crates/ffinder-service-host/src/lib.rs`
- Modify: `crates/ffinder-service-host/tests/autonomous_runtime.rs`
- Modify: `crates/ffinder-app/src/tray.rs`
- Modify: `crates/ffinder-app/src/lib.rs`
- Modify: `crates/ffinder-app/tests/tray.rs`

**Interfaces:**
- Consumes `HealthTimelineStore` and the Task 2 fixed `PortableChildRestarted` request.
- Produces `default_health_timeline_path() -> PathBuf` under the same service data root as folder-root config.
- Host records `ServiceStarted` before autonomous serving and `ServiceStopped` after a clean stop attempt.
- Tray shell sends `IpcRequest::PortableChildRestarted` only after its controller schedules a portable restart.

- [x] **Step 1: Write failing lifecycle/tray tests**

```rust
#[test]
fn autonomous_host_persists_start_and_stop_events_across_restart() {
    let path = temp_path("health-timeline");
    run_autonomous_host_once(&path);
    let timeline = HealthTimelineStore::load(&path).unwrap();
    assert!(timeline.events().iter().any(DiagnosticEvent::is_service_started));
    assert!(timeline.events().iter().any(DiagnosticEvent::is_service_stopped));
}

#[test]
fn portable_restart_notifies_service_with_fixed_event_request() {
    let request = notify_portable_restart(&mut fake_client()).unwrap();
    assert_eq!(request, IpcRequest::PortableChildRestarted);
}
```

- [x] **Step 2: Run tests red**

Run: `rtk cargo test -p ffinder-service-host --test autonomous_runtime; rtk cargo test -p ffinder-app --test tray`

Expected: FAIL because lifecycle persistence and the fixed restart notification do not exist.

- [x] **Step 3: Implement host/tray wiring**

```rust
pub fn default_health_timeline_path() -> PathBuf {
    default_folder_root_config_path().with_file_name("health-timeline.ffdiag")
}
```

Load the timeline before host startup; on load error start an empty timeline and retain an actionable safe startup condition. Save after each recorded event with atomic replacement. Keep all tray controller state pure; only the shell-side action executor sends the fixed notification through its existing negotiated IPC client.

- [x] **Step 4: Run lifecycle/tray tests green**

Run: `rtk cargo test -p ffinder-service-host --test autonomous_runtime; rtk cargo test -p ffinder-app --test tray`

Expected: PASS.

- [x] **Step 5: Commit host/tray slice**

```powershell
git add crates/ffinder-service-host crates/ffinder-app
git commit -m "feat: persist lifecycle recovery diagnostics"
```

### Task 4: Export the explicit timeline and retain read-only repair behavior [complete]

**Files:**
- Modify: `crates/ffinder-cli/src/lib.rs`
- Modify: `crates/ffinder-cli/tests/automation_cli.rs`
- Modify: `docs/07_security_privacy_legal.md`
- Modify: `docs/23_troubleshooting.md`

**Interfaces:**
- Consumes `IpcResponse::DiagnosticsTimeline { timeline }`.
- `collect_diagnostics_state` returns `(StatusResponse, Vec<FolderRootStatus>, HealthTimeline)`.
- `write_diagnostics_bundle` writes `health-timeline.json` and lists it in `FFINDER-DIAGNOSTICS.txt`.

- [x] **Step 1: Write failing CLI/privacy tests**

```rust
#[test]
fn diagnostics_bundle_includes_explicit_health_timeline_without_private_data() {
    let outcome = run_cli(&["ffinder", "diagnostics", "bundle", output_dir]);
    let timeline = fs::read_to_string(Path::new(output_dir).join("health-timeline.json")).unwrap();
    assert!(timeline.contains("reconciliation_succeeded"));
    assert!(!timeline.contains("C:\\\\private"));
    assert!(!timeline.contains("search_query"));
}

#[test]
fn diagnostics_repair_plan_stays_read_only_when_timeline_reports_failure() {
    let outcome = run_cli(&["ffinder", "diagnostics", "repair-plan", "--output", "json"]);
    assert_eq!(outcome.exit_code, EXIT_SUCCESS);
    assert_eq!(fake_client.mutation_requests(), 0);
}
```

- [x] **Step 2: Run tests red**

Run: `rtk cargo test -p ffinder-cli --test automation_cli diagnostics_`

Expected: FAIL because collection does not fetch/render a timeline and bundles contain no timeline file.

- [x] **Step 3: Implement explicit timeline output and docs**

```rust
let timeline = match client.send(IpcRequest::DiagnosticsTimeline) {
    Ok(IpcResponse::DiagnosticsTimeline { timeline }) => timeline,
    Ok(response) => return Err(ipc_response_outcome(response, output)),
    Err(error) => return Err(transport_error_outcome(error, output)),
};
```

Render only event timestamp/kind/safe subject/reason and authoritative per-root timestamp. Add `health_timeline\thealth-timeline.json` to the bundle manifest. Update security and troubleshooting documentation with the explicit-export, retention, and no-auto-repair guarantees.

- [x] **Step 4: Run CLI tests green**

Run: `rtk cargo test -p ffinder-cli --test automation_cli diagnostics_`

Expected: PASS.

- [x] **Step 5: Commit CLI/docs slice**

```powershell
git add crates/ffinder-cli docs/07_security_privacy_legal.md docs/23_troubleshooting.md
git commit -m "feat: export health timeline diagnostics"
```

### Task 5: Integrate and verify Task 8

**Files:**
- Modify: `docs/superpowers/plans/2026-07-26-next-iteration.md`
- Modify: `project-progress/Progress.md`
- Modify: `C:/obsidian-vaults/FFinder/Tasks.md`
- Modify: `C:/obsidian-vaults/FFinder/Session Log.md`

**Interfaces:**
- Verifies the Task 1–4 public contracts with all workspace consumers.
- Marks the first seven prioritized backlog items complete only after verification evidence is fresh.

- [ ] **Step 1: Run focused cross-crate verification**

Run: `rtk cargo test -p ffinder-diagnostics; rtk cargo test -p ffinder-ipc; rtk cargo test -p ffinder-daemon; rtk cargo test -p ffinder-service-host; rtk cargo test -p ffinder-app; rtk cargo test -p ffinder-cli --test automation_cli`

Expected: PASS with no test failures.

- [ ] **Step 2: Run formatting and full verification**

Run: `rtk cargo fmt --all -- --check; powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1; rtk git diff --check`

Expected: all commands exit 0.

- [ ] **Step 3: Update the execution records**

Mark Task 8 and prioritized backlog items 1–7 complete in the iteration plan only after the full verifier passes. Update `project-progress/Progress.md` Resume Snapshot, Next Action, and Blockers; update the four required Obsidian notes at completion.

- [ ] **Step 4: Commit final Task 8 records**

```powershell
git add docs/superpowers/plans/2026-07-26-next-iteration.md project-progress/Progress.md
git commit -m "docs: record Task 8 diagnostics completion"
```
