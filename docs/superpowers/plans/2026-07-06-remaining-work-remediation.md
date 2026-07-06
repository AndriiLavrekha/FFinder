# Remaining Work Remediation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Convert the remaining-work inventory into a sequenced, testable remediation program that closes implementable gaps first and leaves only explicit manual release validation or future opt-in V2 runtime work.

**Architecture:** Start with the production service-host foundation because it unblocks real folder runtime hosting, release packaging truthfulness, and later installer/MSI work. Keep service, watcher, scheduler, V1 hardening, and V2 runtime promotion as separate tracks with their own tests and commits. Do not promote any V2 runtime capability until its threat model, authorization boundary, persistence behavior, and release criteria are separately accepted.

**Tech Stack:** Rust workspace crates, Windows named pipes through the existing `ffinder-ipc` transport, PowerShell packaging scripts, `windows-sys` for Windows-only service/watch APIs, project-owned Markdown docs and progress notes.

## Global Constraints

- Use TDD: add focused failing tests before production changes.
- Use `rtk` for shell commands in this repository.
- Use `scripts/verify-rust.ps1` for full Rust verification because plain `cargo test --workspace` is unreliable on this machine.
- Keep MSI install/upgrade/uninstall workflow polish deferred until the production service executable and service lifecycle are complete.
- Do not bypass service-side authorization from CLI, GUI, watcher, scheduler, or repair workflows.
- Keep folder fallback roots stale unless a future production watcher baseline can prove freshness.
- Keep V2 capabilities disabled by default until separate threat-model and opt-in gates are accepted.
- Update `docs/33_remaining_work.md`, `project-progress/`, and Obsidian notes at each milestone.

---

## Track 1: Production Service Host Foundation

Purpose: create a production service-host executable that can load persisted folder-root configuration, host IPC, and expose honest service lifecycle behavior without an installer yet.

### Task 1.1: Add Service Host Crate And Config Model

**Files:**
- Modify: `Cargo.toml`
- Create: `crates/ffinder-service-host/Cargo.toml`
- Create: `crates/ffinder-service-host/src/lib.rs`
- Create: `crates/ffinder-service-host/src/main.rs`
- Create: `crates/ffinder-service-host/tests/config.rs`
- Modify: `docs/33_remaining_work.md`

**Interfaces:**
- Produces: `ServiceHostConfig { pipe_name: String, folder_root_config_path: PathBuf, request_limit: Option<usize> }`
- Produces: `ServiceHostConfig::from_args<I, S>(args: I) -> Result<Self, ServiceHostConfigError>`
- Produces: `default_folder_root_config_path() -> PathBuf`

- [ ] **Step 1: Write failing config tests**

```rust
use std::path::PathBuf;

use ffinder_service_host::{ServiceHostConfig, ServiceHostConfigError};

#[test]
fn service_host_config_accepts_explicit_folder_root_config_path() {
    let config = ServiceHostConfig::from_args([
        "ffinder-service-host",
        "--pipe",
        "ffinder-prod",
        "--folder-root-config",
        "D:/state/folder-roots.ffroots",
        "--request-limit",
        "25",
    ])
    .expect("config parses");

    assert_eq!(config.pipe_name(), "ffinder-prod");
    assert_eq!(
        config.folder_root_config_path(),
        &PathBuf::from("D:/state/folder-roots.ffroots")
    );
    assert_eq!(config.request_limit(), Some(25));
}

#[test]
fn service_host_config_rejects_missing_folder_root_config_value() {
    let error = ServiceHostConfig::from_args(["ffinder-service-host", "--folder-root-config"])
        .unwrap_err();

    assert_eq!(error, ServiceHostConfigError::MissingValue("--folder-root-config"));
}
```

- [ ] **Step 2: Run RED**

Run:

```powershell
rtk powershell -NoProfile -Command "`$env:RUSTC=(& rustup which rustc).Trim(); `$env:RUSTDOC=(& rustup which rustdoc).Trim(); `$env:CARGO_TARGET_DIR='target/service-host-config-red'; rustup run stable cargo test -p ffinder-service-host --test config"
```

Expected: compile failure because `ffinder-service-host` does not exist.

- [ ] **Step 3: Implement minimal crate and parser**

Implement `ServiceHostConfig` with only `--pipe`, `--folder-root-config`, and `--request-limit`. Default `folder_root_config_path` should use `%ProgramData%\FFinder\folder-roots.ffroots` on Windows and a deterministic temp/local fallback on non-Windows tests.

- [ ] **Step 4: Run GREEN**

Run the same focused command. Expected: config tests pass.

- [ ] **Step 5: Verify and commit**

Run:

```powershell
rtk cargo fmt --all
rtk powershell -NoProfile -Command "`$env:RUSTC=(& rustup which rustc).Trim(); `$env:RUSTDOC=(& rustup which rustdoc).Trim(); `$env:CARGO_TARGET_DIR='target/service-host-config-clippy'; rustup run stable cargo clippy -p ffinder-service-host --all-targets -- -D warnings"
rtk git diff --check
```

Commit:

```powershell
rtk git add Cargo.toml crates\ffinder-service-host docs\33_remaining_work.md
rtk git commit -m "Add service host config foundation"
```

### Task 1.2: Host Bounded Named-Pipe Service Loop

**Files:**
- Modify: `crates/ffinder-service-host/src/lib.rs`
- Create: `crates/ffinder-service-host/tests/serve.rs`
- Modify: `crates/ipc/src/lib.rs` only if the existing `NamedPipeDevServer` needs a production-safe reusable bounded loop helper.

**Interfaces:**
- Consumes: `ServiceHostConfig`
- Produces: `run_service_host_once(config: ServiceHostConfig) -> Result<ServiceHostReport, ServiceHostError>`
- Produces: `run_service_host_request_count(config: ServiceHostConfig, request_count: usize) -> Result<ServiceHostReport, ServiceHostError>`
- Produces: `ServiceHostReport { requests_served: usize, folder_root_config_path: PathBuf }`

- [ ] **Step 1: Write failing serve test**

```rust
use ffinder_ipc::{
    ClientIdentity, IpcEnvelope, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport,
    RequestId,
};
use ffinder_service_host::{run_service_host_request_count, ServiceHostConfig};

#[test]
fn service_host_serves_status_over_named_pipe_with_persisted_folder_config_path() {
    let unique = format!("ffinder-service-host-test-{}", std::process::id());
    let pipe = NamedPipeName::new(&unique).expect("pipe name");
    let config_path = std::env::temp_dir().join(format!("{unique}.ffroots"));
    let _ = std::fs::remove_file(&config_path);

    let config = ServiceHostConfig::from_args([
        "ffinder-service-host",
        "--pipe",
        &unique,
        "--folder-root-config",
        config_path.to_str().unwrap(),
        "--request-limit",
        "1",
    ])
    .expect("config parses");

    let server = std::thread::spawn(move || {
        run_service_host_request_count(config, 1).expect("service host runs")
    });

    let response = NamedPipeTransport::send(
        &pipe,
        &IpcEnvelope::request(
            RequestId::new(1),
            ClientIdentity::local_user("S-1-5-21-test"),
            IpcRequest::Status,
        ),
        std::time::Duration::from_secs(5),
    )
    .expect("status response");

    assert!(matches!(
        response.payload(),
        ffinder_ipc::IpcPayload::Response(IpcResponse::Status(_))
    ));

    let report = server.join().expect("server thread joins");
    assert_eq!(report.requests_served(), 1);
    assert_eq!(report.folder_root_config_path(), &config_path);
}
```

- [ ] **Step 2: Run RED**

Expected: missing `run_service_host_request_count` and `ServiceHostReport`.

- [ ] **Step 3: Implement minimal bounded loop**

Build `ServiceCore::with_folder_root_config_file(ServiceState::ready(...), ServiceLimits::default(), config.folder_root_config_path().to_path_buf())` and reuse the named-pipe serving path for exactly `request_count` requests. Keep it bounded and testable; do not install a Windows service in this task.

- [ ] **Step 4: Run GREEN and commit**

Run focused service-host tests, `rtk git diff --check`, and focused clippy. Commit `Add bounded service host loop`.

### Task 1.3: Package Service Host In Portable ZIP

**Files:**
- Modify: `scripts/package-release.ps1`
- Modify: `scripts/test-release-packaging.ps1`
- Modify: `docs/21_user_guide.md`
- Modify: `docs/22_admin_guide.md`
- Modify: `docs/26_known_limitations.md`

**Interfaces:**
- Produces package content: `bin/ffinder-service-host.exe`
- Produces release metadata line: `ServiceHost: included`
- Keeps MSI metadata: `MSI: not-built`

- [ ] **Step 1: Write failing packaging test**

Add assertions in `scripts/test-release-packaging.ps1` that the portable ZIP contains `bin/ffinder-service-host.exe` and that `RELEASE-METADATA.txt` labels the service host as included but not installed.

- [ ] **Step 2: Run RED**

Run:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-release-packaging.ps1
```

Expected: failure because the package script does not include the service host.

- [ ] **Step 3: Update packaging script**

Build/copy `ffinder-service-host.exe` beside CLI and GUI. Keep portable mode documented as not registering the service.

- [ ] **Step 4: Run GREEN and full verification**

Run packaging test, real package build with `-NoMsi`, `rtk git diff --check`, and full `scripts/verify-rust.ps1`. Commit `Package service host portable artifact`.

---

## Track 2: Windows Service Lifecycle Model And SCM Adapter

Purpose: add the Windows service lifecycle boundary after the service host exists, without doing MSI polish first.

### Task 2.1: Add Service Lifecycle Planning Model

**Files:**
- Create: `crates/ffinder-service-host/tests/lifecycle_plan.rs`
- Modify: `crates/ffinder-service-host/src/lib.rs`
- Modify: `docs/22_admin_guide.md`
- Modify: `docs/33_remaining_work.md`

**Interfaces:**
- Produces: `ServiceLifecycleAction::{Install, Start, Stop, Uninstall}`
- Produces: `ServiceLifecyclePlan { service_name, executable_path, config_path, action }`
- Produces: `plan_service_lifecycle_action(action, executable_path, config_path) -> Result<ServiceLifecyclePlan, ServiceLifecycleError>`

Steps: write failing tests for install/uninstall plan validation, implement pure model, verify focused tests and clippy, commit.

### Task 2.2: Add Windows-Only SCM Adapter Behind A Safe Boundary

**Files:**
- Create: `crates/ffinder-service-host/tests/scm_adapter.rs`
- Modify: `crates/ffinder-service-host/Cargo.toml`
- Modify: `crates/ffinder-service-host/src/lib.rs`
- Modify: `docs/16_unsafe_code_policy.md` only if new unsafe code is required.

**Interfaces:**
- Produces: `WindowsServiceManager`
- Produces: `ServiceManager::install(plan)`, `start(name)`, `stop(name)`, `uninstall(name)`

Steps: start with pure command-construction and error-mapping tests; then add Windows-only adapter using documented Windows APIs. Gate live SCM tests behind `#[ignore]` because they require elevation. Commit only after focused tests and full verification pass.

### Task 2.3: Add Manual SCM Smoke Checklist

**Files:**
- Modify: `docs/24_alpha_release_checklist.md`
- Modify: `docs/23_troubleshooting.md`
- Modify: `docs/33_remaining_work.md`

Steps: add exact manual commands for elevated install/start/status/stop/uninstall smoke. Keep MSI polish separate.

---

## Track 3: Folder Runtime Hosting

Purpose: host the already-tested folder watcher event and reconciliation contracts in production service runtime.

### Task 3.1: Add Folder Watcher Runtime Boundary

**Files:**
- Create: `crates/daemon/tests/folder_watch_runtime.rs`
- Modify: `crates/daemon/src/lib.rs`
- Modify: `crates/ffinder-service-host/src/lib.rs`
- Modify: `docs/20_folder_indexing_fallback.md`
- Modify: `docs/33_remaining_work.md`

**Interfaces:**
- Produces: `FolderWatcherRuntime`
- Produces: `FolderWatcherEvent { root_id: String, kind: FolderRootWatchEventKind, path: PathBuf }`
- Produces: `FolderWatcherRuntime::poll_once() -> Vec<FolderWatcherEvent>`

Steps: first implement an injectable fake watcher runtime that proves events translate into IPC `FolderRootWatchEvent`. Then add Windows `ReadDirectoryChangesW` hosting only behind a small safe wrapper with ignored live tests.

### Task 3.2: Add Reconciliation Scheduler

**Files:**
- Create: `crates/daemon/tests/folder_reconciliation_scheduler.rs`
- Modify: `crates/daemon/src/lib.rs`
- Modify: `crates/ffinder-service-host/src/lib.rs`

**Interfaces:**
- Produces: `FolderReconciliationScheduler`
- Produces: `next_due_roots(now) -> Vec<String>`
- Produces: bounded tick method that sends `FolderRootReconcile { force: true }`

Steps: TDD a deterministic scheduler using fake time, enforce max roots per tick, verify it does not spin unboundedly, commit.

### Task 3.3: Live Network And Removable Validation

**Files:**
- Modify: `docs/24_alpha_release_checklist.md`
- Modify: `docs/33_remaining_work.md`
- Create optional ignored smoke tests only if the machine has stable paths.

Steps: document and run manual checks with the actual service user context. Record results in release notes/progress, not as automated claims unless tests are repeatable.

---

## Track 4: Release Packaging And MSI

Purpose: build installable artifacts after the production service host and SCM lifecycle exist.

### Task 4.1: Installer Project Preflight

**Files:**
- Create: installer project files only after selecting toolchain.
- Modify: `docs/15_release_distribution.md`
- Modify: `docs/33_remaining_work.md`

Decision gate: choose installer technology after service-host and SCM smoke pass. Candidate options are WiX or another explicit Windows installer tool; record the decision before implementation.

### Task 4.2: MSI Install/Upgrade/Uninstall Workflow

Files and steps depend on Task 4.1 decision. Required tests:
- install registers service;
- upgrade preserves or migrates config;
- uninstall removes service registration;
- retained user data is documented;
- reboot-start behavior is verified or manual-start behavior is documented.

This is intentionally after service-host and SCM adapter work, matching the user direction to defer MSI polish until the project is broader and complete.

---

## Track 5: V1 Hardening Evidence

Purpose: turn current deterministic gates into measured release evidence.

### Task 5.1: Hardware Baseline Capture

**Files:**
- Create: `scripts/measure-v1-baseline.ps1`
- Create: `docs/34_v1_baseline_results.md`
- Modify: `docs/28_v1_performance_regression.md`
- Modify: `docs/33_remaining_work.md`

Steps: TDD script argument validation first; generate repeatable JSON/Markdown output; run on named hardware; then decide wall-clock gates from evidence.

### Task 5.2: Live ReFS Smoke

**Files:**
- Modify: `docs/31_refs_capability_hardening.md`
- Modify: `docs/24_alpha_release_checklist.md`
- Modify: `docs/33_remaining_work.md`

Steps: add exact ignored smoke command and manual checklist; run only on a suitable ReFS volume; record outcome.

### Task 5.3: Alpha Issue Regression Intake

**Files:**
- Modify: `crates/alpha-triage`
- Modify: `crates/v1-regression`
- Modify: `docs/29_alpha_issue_triage.md`

Steps: for each real alpha issue, write a failing focused test in the relevant crate before fixing. Use the alpha triage scaffold to mark issue-specific tests as V1 blockers or non-blockers.

### Task 5.4: Mutating Repair Workflow Design

**Files:**
- Modify: `docs/13_decision_log.md`
- Modify: `docs/23_troubleshooting.md`
- Add IPC/CLI tests only after a specific repair mutation is approved.

Steps: start with one mutation at a time, e.g. `FolderRootReconcile` already exists but CLI repair must remain explicit. Do not add a broad “repair all” command.

### Task 5.5: Shell Integration Security Review

**Files:**
- Create: `docs/adr/0002-shell-integration-security.md`
- Modify: `docs/25_security_model.md`
- Modify code only after ADR acceptance.

Steps: document shell action attack surface, consent UX, command invocation, path quoting, and service authorization. Implementation waits for accepted ADR.

---

## Track 6: V2 Runtime Promotion

Purpose: keep Phase 11 prototypes isolated until a capability is explicitly promoted.

### Task 6.1: V2 Capability Promotion Template

**Files:**
- Create: `docs/superpowers/plans/YYYY-MM-DD-v2-capability-template.md`
- Modify: `docs/32_v2_advanced_foundation.md`
- Modify: `docs/33_remaining_work.md`

Each promoted V2 capability must include:
- reviewed threat model;
- explicit opt-in storage;
- service authorization boundary;
- persistence/migration behavior;
- failure and rollback behavior;
- release acceptance criteria.

### Task 6.2: Runtime Content Extraction

Only start after Task 6.1 is accepted. Required first tests:
- extractor crash does not crash service;
- timeout kills work;
- disallowed extension rejects before launch;
- extracted content is opt-in and namespace-isolated.

### Task 6.3: Runtime Duplicate Hashing

Only start after Task 6.1 is accepted. Required first tests:
- hash work respects queued-byte budget;
- cancellation releases capacity;
- file read errors isolate to one candidate;
- duplicate groups are generation-scoped.

### Task 6.4: Local API Server

Only start after Task 6.1 is accepted. Required first tests:
- rejects non-loopback bind;
- rejects missing auth;
- enforces request-size and rate limits;
- never bypasses service authorization.

### Task 6.5: Plugin Runtime

Only start after Task 6.1 is accepted. Required first tests:
- unsigned plugin never loads;
- unreviewed plugin never loads;
- mutating capability is rejected by default;
- plugin failure is isolated.

### Task 6.6: ACL-Aware Runtime

Only start after Task 6.1 is accepted. Required first tests:
- missing ACL state fails closed;
- unknown identity fails closed;
- explicit deny beats allow;
- cache invalidation occurs when identity or ACL snapshot changes.

## Verification Plan

Every implementation task must run:

```powershell
rtk cargo fmt --all
rtk git diff --check
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
```

Focused task-specific tests and clippy must run before the full verifier. Manual/elevated tests must be recorded as manual evidence, not automated success.

## Commit Plan

Commit after each independently verified task. Push after each track checkpoint. Keep progress commits separate when the implementation commit is already pushed.

## Self-Review

- Spec coverage: every item in `docs/33_remaining_work.md` maps to one track above.
- Placeholder scan: MSI and V2 runtime work are gated by explicit prerequisite decisions, not left as vague implementation steps.
- Type consistency: new service-host interfaces are named consistently across Track 1 and Track 2.

