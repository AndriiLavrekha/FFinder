# Unified Application Shell Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship one primary `ffinder.exe` containing a background service role and a per-user tray/HUD role, connected through the existing named-pipe IPC, with authorized shutdown, autonomous folder watching, startup registration, and single-binary packaging.

**Architecture:** New `crates/ffinder-app` owns the single binary and first-argument role dispatch (`service` / `tray` / `gui` / `admin` / CLI fallthrough). The service role and tray role run as separate processes (Session 0 constraint). IPC gains protocol v2 with an authorized `Shutdown` verb and an interruptible OVERLAPPED pipe accept. The daemon gains a thread-hosted nonblocking watcher that satisfies the existing fail-closed `Autonomous` gate. Spec: `docs/superpowers/specs/2026-07-22-unified-app-shell-design.md`.

**Tech Stack:** Rust 2024 workspace (rust 1.85 floor), hand-rolled Win32 FFI (no external Windows crates), eframe/egui 0.32.3, PowerShell packaging/smoke scripts.

**Verification environment note (mandatory):** plain `cargo test` is broken on this machine (chocolatey shadowing). Every cargo command in this plan must run as:

```powershell
$env:CARGO_TARGET_DIR = 'target/stable-msvc'
rustup run stable cargo <args>
```

Full-workspace gate per task group: `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`. Work happens on branch `unified-app-shell`.

---

## Milestone 1 — Unified binary dispatch

> **Status: COMPLETE** (2026-07-22). Commits: `5981373` (1.1 role parser), `fdfbe06` (1.2 unified binary), `71edbd3` (1.3 pipe default), `fe820b1` (1.4 packaging/smoke scripts), `ef6960f` (review fix: `service` subcommand in SCM install binPath + scm_adapter test). Spec + quality reviews passed per task; full `verify-rust.ps1`, both script tests, and a real dry-run smoke passed.

### Task 1.1: Role parser in new `crates/ffinder-app`

**Files:**
- Create: `crates/ffinder-app/Cargo.toml`
- Create: `crates/ffinder-app/src/lib.rs`
- Create: `crates/ffinder-app/tests/role_dispatch.rs`
- Modify: `Cargo.toml` (workspace members: add `crates/ffinder-app` after `crates/ffinder-cli`)

- [ ] **Step 1: Create crate skeleton**

`crates/ffinder-app/Cargo.toml`:

```toml
[package]
name = "ffinder-app"
version = "0.0.0"
edition.workspace = true
license.workspace = true
repository.workspace = true
rust-version.workspace = true

[lib]
name = "ffinder_app"
path = "src/lib.rs"

[dependencies]
ffinder-cli = { path = "../ffinder-cli" }
ffinder-gui = { path = "../ffinder-gui" }
ffinder-ipc = { path = "../ipc" }
ffinder-service-host = { path = "../ffinder-service-host" }
```

(No `[[bin]]` yet — added in Task 1.2.) Add `"crates/ffinder-app",` to workspace `members` in root `Cargo.toml`. Create empty `crates/ffinder-app/src/lib.rs` (just `//! Unified FFinder application shell.`).

- [ ] **Step 2: Write the failing test**

`crates/ffinder-app/tests/role_dispatch.rs`:

```rust
use ffinder_app::{AppRole, parse_role};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|value| (*value).to_string()).collect()
}

#[test]
fn service_first_argument_selects_service_role_and_keeps_flags() {
    let role = parse_role(&args(&[
        "ffinder.exe",
        "service",
        "--pipe",
        "ffinder-service",
        "--windows-service",
    ]));
    assert_eq!(
        role,
        AppRole::Service(args(&[
            "--pipe",
            "ffinder-service",
            "--windows-service"
        ]))
    );
}

#[test]
fn tray_and_gui_first_arguments_select_ui_roles() {
    assert_eq!(parse_role(&args(&["ffinder.exe", "tray"])), AppRole::Tray);
    assert_eq!(parse_role(&args(&["ffinder.exe", "gui"])), AppRole::Gui);
}

#[test]
fn admin_first_argument_selects_admin_role_with_remaining_args() {
    let role = parse_role(&args(&["ffinder.exe", "admin", "shutdown"]));
    assert_eq!(role, AppRole::Admin(args(&["shutdown"])));
}

#[test]
fn unknown_first_argument_falls_through_to_cli_with_full_args() {
    let full = args(&["ffinder.exe", "status", "--output", "json"]);
    assert_eq!(parse_role(&full), AppRole::Cli(full.clone()));
}

#[test]
fn empty_args_fall_through_to_cli() {
    let full = args(&["ffinder.exe"]);
    assert_eq!(parse_role(&full), AppRole::Cli(full.clone()));
}
```

- [ ] **Step 3: Run test to verify it fails**

```powershell
$env:CARGO_TARGET_DIR = 'target/stable-msvc'
rustup run stable cargo test -p ffinder-app --test role_dispatch
```

Expected: FAIL — `parse_role`/`AppRole` not found.

- [ ] **Step 4: Implement `parse_role` in `crates/ffinder-app/src/lib.rs`**

```rust
//! Unified FFinder application shell: one binary, explicit role dispatch.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppRole {
    /// Background service role; payload is the argument list after `service`.
    Service(Vec<String>),
    /// Per-user tray + in-process HUD role.
    Tray,
    /// Plain window (previous `ffinder-gui` behavior).
    Gui,
    /// Administrative commands; payload is the argument list after `admin`.
    Admin(Vec<String>),
    /// Existing CLI verbs; payload is the full unmodified argument list.
    Cli(Vec<String>),
}

pub fn parse_role(args: &[String]) -> AppRole {
    match args.get(1).map(String::as_str) {
        Some("service") => AppRole::Service(args[2..].to_vec()),
        Some("tray") => AppRole::Tray,
        Some("gui") => AppRole::Gui,
        Some("admin") => AppRole::Admin(args[2..].to_vec()),
        _ => AppRole::Cli(args.to_vec()),
    }
}
```

- [ ] **Step 5: Run test to verify it passes**

Same command as Step 3. Expected: PASS (5 tests).

- [ ] **Step 6: Format, lint, commit**

```powershell
rtk cargo fmt --all
rustup run stable cargo clippy -p ffinder-app --all-targets -- -D warnings
git add Cargo.toml crates/ffinder-app
git commit -m "feat: add ffinder-app role parser for unified binary dispatch"
```

### Task 1.2: Move the `ffinder` binary into `ffinder-app`

**Files:**
- Modify: `crates/ffinder-app/Cargo.toml` (add `[[bin]]`)
- Create: `crates/ffinder-app/src/main.rs`
- Modify: `crates/ffinder-cli/Cargo.toml` (delete the `[[bin]]` section, lines 9–11)
- Delete: `crates/ffinder-cli/src/main.rs`
- Modify: `crates/ffinder-gui/Cargo.toml` (delete `[[bin]]`), delete `crates/ffinder-gui/src/main.rs` — but first move its startup logic into the lib (Step 2)
- Modify: `crates/ffinder-service-host/Cargo.toml` (delete `[[bin]]`), delete `crates/ffinder-service-host/src/main.rs`
- Modify: `crates/ffinder-gui/src/lib.rs` (add `run_gui_app`)
- Modify: `crates/ffinder-service-host/src/lib.rs` (add `run_service_role`)

- [ ] **Step 1: Add `run_gui_app` to `crates/ffinder-gui/src/lib.rs`**

Port the current `crates/ffinder-gui/src/main.rs` body (including its `StartupErrorClient`) into a public lib function so the unified binary can call it:

```rust
/// Runs the plain-window GUI app (previous `ffinder-gui.exe` behavior).
pub fn run_gui_app() -> eframe::Result {
    let client: Box<dyn GuiIpcClient> = match RealGuiIpcClient::default_local_service() {
        Ok(client) => Box::new(client),
        Err(error) => Box::new(StartupErrorClient { error }),
    };
    let options = eframe::NativeOptions::default();
    eframe::run_native(
        "FFinder",
        options,
        Box::new(move |_cc| Ok(Box::new(FFinderGuiApp::new(client)))),
    )
}

struct StartupErrorClient {
    error: GuiServiceError,
}

impl GuiIpcClient for StartupErrorClient {
    fn send(
        &mut self,
        _request: ffinder_ipc::IpcRequest,
    ) -> Result<ffinder_ipc::IpcResponse, GuiServiceError> {
        Err(self.error.clone())
    }
}
```

- [ ] **Step 2: Add `run_service_role` to `crates/ffinder-service-host/src/lib.rs`**

Port the current `crates/ffinder-service-host/src/main.rs` logic into a lib function taking pre-split role args (argv0 is re-synthesized because `ServiceHostConfig::from_args` skips the first element):

```rust
/// Runs the background service role from role-scoped arguments
/// (the argument list after the `service` subcommand). Returns a process exit code.
pub fn run_service_role(role_args: &[String]) -> i32 {
    let mut args: Vec<std::ffi::OsString> = vec!["ffinder-service".into()];
    args.extend(role_args.iter().map(std::ffi::OsString::from));
    let config = match ServiceHostConfig::from_args(args) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("ffinder service configuration error: {error}");
            return 2;
        }
    };
    if config.windows_service() {
        return match run_windows_service(config) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("ffinder service runtime error: {error}");
                1
            }
        };
    }
    let request_count = config.request_limit().unwrap_or(usize::MAX);
    match run_service_host_request_count(config, request_count) {
        Ok(report) => {
            println!(
                "ffinder service stopped after serving {} request(s); folder_root_config={}",
                report.requests_served(),
                report.folder_root_config_path().display()
            );
            0
        }
        Err(error) => {
            eprintln!("ffinder service runtime error: {error}");
            1
        }
    }
}
```

- [ ] **Step 3: Create `crates/ffinder-app/src/main.rs`**

```rust
use ffinder_app::{AppRole, parse_role};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match parse_role(&args) {
        AppRole::Service(role_args) => {
            std::process::exit(ffinder_service_host::run_service_role(&role_args));
        }
        AppRole::Tray => {
            // Tray role lands in Milestone 4; until then reuse the plain window.
            if let Err(error) = ffinder_gui::run_gui_app() {
                eprintln!("ffinder tray startup error: {error}");
                std::process::exit(1);
            }
        }
        AppRole::Gui => {
            if let Err(error) = ffinder_gui::run_gui_app() {
                eprintln!("ffinder gui startup error: {error}");
                std::process::exit(1);
            }
        }
        AppRole::Admin(role_args) => {
            // Admin commands land in Milestone 6.
            eprintln!(
                "ffinder admin: unknown or not-yet-supported command: {:?}",
                role_args
            );
            std::process::exit(2);
        }
        AppRole::Cli(full_args) => {
            let outcome = ffinder_cli::run(full_args);
            if !outcome.stdout.is_empty() {
                print!("{}", outcome.stdout);
            }
            if !outcome.stderr.is_empty() {
                eprint!("{}", outcome.stderr);
            }
            std::process::exit(outcome.exit_code);
        }
    }
}
```

Add to `crates/ffinder-app/Cargo.toml`:

```toml
[[bin]]
name = "ffinder"
path = "src/main.rs"
```

- [ ] **Step 4: Remove old binaries**

- Delete `[[bin]]` sections from `crates/ffinder-cli/Cargo.toml`, `crates/ffinder-gui/Cargo.toml`, `crates/ffinder-service-host/Cargo.toml`.
- Delete `crates/ffinder-cli/src/main.rs`, `crates/ffinder-gui/src/main.rs`, `crates/ffinder-service-host/src/main.rs`.

- [ ] **Step 5: Build and run the full verifier**

```powershell
$env:CARGO_TARGET_DIR = 'target/stable-msvc'
rustup run stable cargo build -p ffinder-app
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
```

Expected: build produces `target/stable-msvc/debug/ffinder.exe`; verifier passes (fmt, clippy, all workspace tests). Also sanity-run:

```powershell
target/stable-msvc/debug/ffinder.exe status
```

Expected: service-unavailable CLI error (exit 3) — proves CLI fallthrough works without a running service.

- [ ] **Step 6: Commit**

```powershell
git add -A crates Cargo.toml
git commit -m "feat: unify CLI, GUI, and service host into single ffinder binary"
```

### Task 1.3: Pipe-name default unification

**Files:**
- Modify: `crates/ffinder-service-host/src/lib.rs:30` (`DEFAULT_PIPE_NAME`)
- Test: `crates/ffinder-service-host/tests/config.rs`

- [ ] **Step 1: Write/adjust the failing test** — in `crates/ffinder-service-host/tests/config.rs`, find the existing default-pipe assertion (asserts `"ffinder-prod"`) and change it to expect the unified default:

```rust
#[test]
fn default_pipe_name_matches_gui_and_cli_default() {
    let config = ServiceHostConfig::from_args(["ffinder-service-host"]).expect("default config");
    assert_eq!(config.pipe_name(), "ffinder-service");
}
```

- [ ] **Step 2: Run to verify it fails** — `rustup run stable cargo test -p ffinder-service-host --test config` → FAIL (still `ffinder-prod`).

- [ ] **Step 3: Implement** — change `crates/ffinder-service-host/src/lib.rs:30` to:

```rust
pub const DEFAULT_PIPE_NAME: &str = "ffinder-service";
```

- [ ] **Step 4: Re-run focused test + grep for stale references**

```powershell
rustup run stable cargo test -p ffinder-service-host --test config
rtk rg -n "ffinder-prod" --hidden -g '!target'
```

Expected: tests PASS; remaining `ffinder-prod` hits only in historical docs — update any hit in `docs/` that documents the current default (check `docs/22_admin_guide.md`, `docs/18_cli_reference.md`).

- [ ] **Step 5: Commit** — `git add -A; git commit -m "fix: unify default pipe name to ffinder-service across roles"`

### Task 1.4: Packaging scripts for single binary

**Files:**
- Modify: `scripts/package-release.ps1` (build list line ~64, staging lines ~91–109, metadata lines ~131–147)
- Modify: `scripts/test-release-packaging.ps1`
- Modify: `scripts/invoke-scm-smoke.ps1` (binPath construction, line ~344)
- Modify: `scripts/test-scm-smoke.ps1` (binPath/doc assertions)

- [ ] **Step 1: RED — update `scripts/test-release-packaging.ps1`** so the fake-build fixture and assertions expect exactly one staged binary `bin/ffinder.exe` (plus MSVC runtime DLLs) and metadata rows `unified-binary=ffinder.exe` and `service-installer=not-included`; assert `ffinder-gui.exe` and `ffinder-service-host.exe` are NOT staged. Run:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-release-packaging.ps1
```

Expected: FAIL (package script still stages three exes).

- [ ] **Step 2: GREEN — update `scripts/package-release.ps1`**: build only `ffinder-app` (`cargo build --release -p ffinder-app`), stage `bin/ffinder.exe`, keep MSVC DLL staging and docs staging unchanged, update metadata rows. Re-run the packaging test → PASS.

- [ ] **Step 3: RED — update `scripts/test-scm-smoke.ps1`** assertions so the expected service binPath is `"<staged>\ffinder.exe" service --windows-service --folder-root-config "<cfg>"`. Run:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-scm-smoke.ps1
```

Expected: FAIL.

- [ ] **Step 4: GREEN — update `scripts/invoke-scm-smoke.ps1`** binPath construction (and its default executable-name validation) accordingly; re-run smoke script test → PASS. Also do a real dry run:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\invoke-scm-smoke.ps1
```

Expected: `outcome=dry-run` evidence written.

- [ ] **Step 5: Full verifier + commit**

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
git add scripts
git commit -m "feat: package single unified ffinder.exe and update SCM smoke binPath"
```

---

## Milestone 2 — IPC v2: Shutdown verb + interruptible serving

> **Status: COMPLETE** (2026-07-22). Commits: `61fa2ab`+`138726b`+`298dac0` (2.1 protocol v2, fail-closed default deny, negotiation range pinning), `ef521ec`+`ae0e497` (2.2 ShutdownPolicy + authorization matrix + SID canonical-form invariant), `bdae31b`+`178202f` (2.3 StopSignal + OVERLAPPED accept, hardened against faulty/silent clients after review), `b43e4ca`+`0fdf4b4` (2.4 Administrators-membership capture, elevation-aware test, `current_process_user_sid`/`current_process_is_admin`), `ae3191e` (2.5 service-host wiring: `run_service_host_until_shutdown`, portable RequireOwnerSid console mode, SCM StopSignal handler with joined worker, `ffinder admin shutdown`, client SQOS identification hardening). All spec + quality reviews passed (2.3/2.4 fixes applied and re-approved); full `verify-rust.ps1` green at every commit.

### Task 2.1: Protocol v2 codec

**Files:**
- Modify: `crates/ipc/src/lib.rs` (`CURRENT_PROTOCOL_VERSION` line ~28; `IpcRequest` lines ~172–202; response enum; `encode_payload`/`decode_payload` lines ~1091–1325)
- Test: `crates/ipc/tests/protocol.rs`

- [ ] **Step 1: Write the failing test** in `crates/ipc/tests/protocol.rs` (follow the existing round-trip test pattern in that file):

```rust
#[test]
fn shutdown_request_and_responses_round_trip_under_protocol_v2() {
    assert_eq!(ffinder_ipc::CURRENT_PROTOCOL_VERSION, 2);
    assert_eq!(ffinder_ipc::MINIMUM_PROTOCOL_VERSION, 1);

    let request = IpcEnvelope::request(7, "S-1-5-21-1-2-3-1001", IpcRequest::Shutdown);
    let decoded = IpcEnvelope::decode(&request.encode().expect("encode")).expect("decode");
    assert_eq!(decoded.payload_request().expect("request"), &IpcRequest::Shutdown);

    let accepted = IpcResponse::ShutdownAccepted;
    let denied = IpcResponse::Error(IpcError::permission_denied(
        "shutdown requires administrator authorization",
    ));
    for response in [accepted, denied] {
        let envelope = IpcEnvelope::response(7, "S-1-5-18", response.clone());
        let decoded = IpcEnvelope::decode(&envelope.encode().expect("encode")).expect("decode");
        assert_eq!(decoded.payload_response().expect("response"), &response);
    }
}
```

Adapt constructor/accessor names to the exact existing `IpcEnvelope` API used by neighboring tests in `protocol.rs` — do not invent new envelope helpers; reuse whatever `search`/`status` round-trip tests use. If `MINIMUM_PROTOCOL_VERSION` does not exist yet, add it (value 1).

- [ ] **Step 2: Run to verify it fails** — `rustup run stable cargo test -p ffinder-ipc --test protocol shutdown_request` → FAIL.

- [ ] **Step 3: Implement**: bump `CURRENT_PROTOCOL_VERSION` to 2; add `pub const MINIMUM_PROTOCOL_VERSION: u8 = 1;`; add `IpcRequest::Shutdown` (encode tag 12, no payload fields) and `IpcResponse::ShutdownAccepted` (tag 112) following the exact tag-match style of tags 11/111 in `encode_payload`/`decode_payload`; update `ProtocolNegotiation` so the served range is `MINIMUM_PROTOCOL_VERSION..=CURRENT_PROTOCOL_VERSION`.

- [ ] **Step 4: Run full ipc protocol suite** — `rustup run stable cargo test -p ffinder-ipc --test protocol` → all PASS (v1 negotiation tests must still pass; fix any test that asserted `CURRENT_PROTOCOL_VERSION == 1` by asserting negotiation of version 1 still succeeds instead).

- [ ] **Step 5: Commit** — `git commit -am "feat: add protocol v2 with Shutdown request and negotiated 1-2 range"`

### Task 2.2: Shutdown authorization policy (pure logic)

**Files:**
- Modify: `crates/ipc/src/lib.rs` (near `ServiceCore`, lines ~535+)
- Test: `crates/ipc/tests/service_core.rs`

- [ ] **Step 1: Write the failing test** in `crates/ipc/tests/service_core.rs`:

```rust
#[test]
fn shutdown_policy_authorizes_owner_sid_and_rejects_others() {
    let policy = ShutdownPolicy::RequireOwnerSid("S-1-5-21-1-2-3-1001".to_string());
    assert!(policy.authorizes("S-1-5-21-1-2-3-1001", false));
    assert!(!policy.authorizes("S-1-5-21-9-9-9-1002", false));
    assert!(!policy.authorizes("S-1-5-21-9-9-9-1002", true));

    let admin_policy = ShutdownPolicy::RequireAdministrators;
    assert!(admin_policy.authorizes("S-1-5-21-1-2-3-1001", true));
    assert!(!admin_policy.authorizes("S-1-5-21-1-2-3-1001", false));
}

#[test]
fn service_core_shutdown_respects_policy_and_flags_stop() {
    let mut core = ServiceCore::new();
    core.set_shutdown_policy(ShutdownPolicy::RequireOwnerSid("S-1-5-21-1-2-3-1001".to_string()));

    let denied = core.handle_request_for_client(
        "S-1-5-21-9-9-9-1002",
        false,
        IpcRequest::Shutdown,
    );
    assert!(matches!(denied, IpcResponse::Error(_)));
    assert!(!core.shutdown_requested());

    let accepted = core.handle_request_for_client(
        "S-1-5-21-1-2-3-1001",
        false,
        IpcRequest::Shutdown,
    );
    assert_eq!(accepted, IpcResponse::ShutdownAccepted);
    assert!(core.shutdown_requested());
}
```

Adapt `ServiceCore::new()` and the request-dispatch entry point name to the existing API in `service_core.rs` tests (`ServiceCore` already has a handle path used by every test there; add the `_for_client(sid, is_admin, request)` variant delegating to it). The `is_admin` boolean is supplied by the transport layer (Task 2.4).

- [ ] **Step 2: Run to verify it fails** — `rustup run stable cargo test -p ffinder-ipc --test service_core shutdown` → FAIL.

- [ ] **Step 3: Implement** in `crates/ipc/src/lib.rs`:

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShutdownPolicy {
    /// Installed (SCM) mode: client must hold BUILTIN\Administrators membership.
    RequireAdministrators,
    /// Portable user-process mode: client SID must equal the service owner SID.
    RequireOwnerSid(String),
    /// Default until configured: every shutdown request is denied.
    Deny,
}

impl ShutdownPolicy {
    pub fn authorizes(&self, client_sid: &str, client_is_admin: bool) -> bool {
        match self {
            Self::RequireAdministrators => client_is_admin,
            Self::RequireOwnerSid(owner) => client_sid == owner,
            Self::Deny => false,
        }
    }
}
```

Store `shutdown_policy: ShutdownPolicy` (default `Deny`) and `shutdown_requested: bool` on `ServiceCore`; add `set_shutdown_policy`, `shutdown_requested()`, and handle `IpcRequest::Shutdown` in the dispatch: authorized → set flag, return `ShutdownAccepted`; otherwise return the existing permission-denied error shape.

- [ ] **Step 4: Run** — full `service_core` suite PASS.

- [ ] **Step 5: Commit** — `git commit -am "feat: add authorized Shutdown handling with owner/admin policy in ServiceCore"`

### Task 2.3: Interruptible pipe accept (stop signal)

**Files:**
- Modify: `crates/ipc/src/lib.rs` (transport section, `serve_one` / `NamedPipeDevServer`, lines ~1805–1887)
- Test: `crates/ipc/tests/named_pipe_transport.rs`

- [ ] **Step 1: Write the failing test** in `crates/ipc/tests/named_pipe_transport.rs`, following the existing live-server test pattern (unique `ffinder-test-*` pipe segment, server thread):

```rust
#[cfg(windows)]
#[test]
fn stop_signal_unblocks_pending_accept_without_client() {
    let pipe = NamedPipeName::new(unique_test_segment("stop-accept")).expect("pipe name");
    let stop = StopSignal::new().expect("stop signal");
    let stop_for_server = stop.clone();
    let server = std::thread::spawn(move || {
        let mut core = ServiceCore::new();
        NamedPipeDevServer::new(pipe, PipeSecurityDescriptor::default_local_service())
            .serve_until_stopped(&mut core, &stop_for_server)
    });
    std::thread::sleep(std::time::Duration::from_millis(200));
    stop.signal();
    let report = server.join().expect("join").expect("serve result");
    assert_eq!(report.requests_served(), 0);
}

#[cfg(windows)]
#[test]
fn accepted_shutdown_request_stops_the_serve_loop() {
    // Server configured with RequireOwnerSid(<current user SID>); client sends
    // Shutdown; serve_until_stopped returns after responding ShutdownAccepted.
    // Obtain the current user SID the same way the existing spoofed-SID test
    // derives the expected server-captured SID.
}
```

Fill the second test body concretely by copying the connection/roundtrip mechanics of `named_pipe_transport_ignores_spoofed_envelope_sid` (tests/named_pipe_transport.rs:99) — it already derives the real client SID server-side; assert the response is `ShutdownAccepted` and that `serve_until_stopped` returns.

- [ ] **Step 2: Run to verify it fails** — `rustup run stable cargo test -p ffinder-ipc --test named_pipe_transport stop_signal` → FAIL (`StopSignal`, `serve_until_stopped` missing).

- [ ] **Step 3: Implement** in the transport module:

- `StopSignal`: wraps a Win32 manual-reset event (`CreateEventW(null, TRUE, FALSE, null)`), `Clone` via `DuplicateHandle` or `Arc<OwnedEventHandle>` (prefer `Arc` around a private RAII handle — simpler, no FFI addition), `signal()` → `SetEvent`, private `handle()` for waits.
- OVERLAPPED accept: create the pipe instance with `FILE_FLAG_OVERLAPPED`; issue `ConnectNamedPipe` with an `OVERLAPPED` carrying a second event; `WaitForMultipleObjects([stop, connect])`; on stop → `CancelIo`, disconnect, return report; on connect → serve the single request synchronously exactly as `serve_one` does today, then loop.
- `serve_until_stopped(&mut ServiceCore, &StopSignal) -> Result<ServeReport, ...>` loops until stop is signaled or `core.shutdown_requested()` becomes true after a served request. Reuse the existing per-request framing/impersonation code paths unchanged.
- New FFI needed in the existing `extern "system"` block: `CreateEventW`, `SetEvent`, `WaitForMultipleObjects`, `CancelIo`, `GetOverlappedResult` (add only those not already declared).

- [ ] **Step 4: Run** — both new tests + full `named_pipe_transport` suite PASS.

- [ ] **Step 5: Commit** — `git commit -am "feat: interruptible OVERLAPPED pipe accept with stop signal and shutdown-driven loop exit"`

### Task 2.4: Real admin-membership capture

**Files:**
- Modify: `crates/ipc/src/lib.rs` (impersonation section, lines ~1990–2024)
- Test: `crates/ipc/tests/named_pipe_transport.rs`

- [ ] **Step 1: Write the failing test** — extend the shutdown live test from Task 2.3: a server with `ShutdownPolicy::RequireAdministrators` must DENY a request from the current (non-elevated test) token:

```rust
#[cfg(windows)]
#[test]
fn admin_policy_denies_shutdown_from_non_elevated_client() {
    // Same harness as accepted_shutdown_request_stops_the_serve_loop, but the
    // policy is RequireAdministrators. Expect IpcResponse::Error(permission
    // denied) and the loop still running (serve one more Status request, then
    // stop via StopSignal).
}
```

(Write the body with the same connection mechanics; this encodes the UAC-filtered-token behavior from the spec: non-elevated clients are denied.)

- [ ] **Step 2: Run to verify it fails** — fails because the transport does not yet pass `client_is_admin` and `ServiceCore` treats it as false/panics per current wiring.

- [ ] **Step 3: Implement** — during impersonation (where the SID is captured), call `CheckTokenMembership(impersonation_token, administrators_sid, &mut is_member)` with the well-known BUILTIN\Administrators SID built via `AllocateAndInitializeSid(SECURITY_NT_AUTHORITY, 2, SECURITY_BUILTIN_DOMAIN_RID, DOMAIN_ALIAS_RID_ADMINS, ...)` (constants: `SECURITY_BUILTIN_DOMAIN_RID = 0x20`, `DOMAIN_ALIAS_RID_ADMINS = 0x220`); free with `FreeSid`. Thread the boolean into `handle_request_for_client`. CI/dev runs are non-elevated, so tests can only assert the deny path — that is exactly the security-relevant branch.

- [ ] **Step 4: Run** — suite PASS. **Step 5: Commit** — `git commit -am "feat: capture client Administrators membership for shutdown authorization"`

### Task 2.5: Service-host wiring + `ffinder admin shutdown`

> **Added from Task 2.4 review:** the client-side pipe connect (`CreateFileW` in the transport) passes no `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`, so a local process squatting the pipe name could impersonate a connecting client at SecurityImpersonation level. Harden the client connect path (at minimum for the elevated `ffinder admin shutdown` helper) to request identification-level impersonation only — `CheckTokenMembership`/`GetTokenInformation` on the server still work with an identification token.

**Files:**
- Modify: `crates/ffinder-service-host/src/lib.rs` (`run_service_host_request_count` area lines ~809–868; `windows_service_main` lines ~917–958; `run_service_role` from Task 1.2)
- Modify: `crates/ffinder-app/src/lib.rs` + `src/main.rs` (admin dispatch)
- Test: `crates/ffinder-service-host/tests/serve.rs`, `crates/ffinder-app/tests/admin_cli.rs`

- [ ] **Step 1: RED (service host)** — add to `crates/ffinder-service-host/tests/serve.rs` a live test `service_host_serves_until_authorized_shutdown`: start `run_service_host_until_shutdown(config, policy)` on a unique test pipe in a thread, send one `Status`, then `Shutdown` from the same user; join must succeed. Model connection mechanics on the existing tests in `serve.rs`. Run focused → FAIL (function missing).

- [ ] **Step 2: GREEN** — implement `run_service_host_until_shutdown(config: ServiceHostConfig, policy: ShutdownPolicy) -> Result<ServiceHostReport, ServiceHostError>` using `serve_until_stopped`; console mode (`run_service_role`) selects `ShutdownPolicy::RequireOwnerSid(current_process_user_sid())` (add a small private helper reading the process token user SID via `OpenProcessToken`/`GetTokenInformation(TokenUser)` — mirror the impersonation SID-string code in `ffinder-ipc`, exposing `pub fn current_process_user_sid() -> Result<String, ...>` from `ffinder-ipc` so both crates share it); `--windows-service` mode selects `RequireAdministrators`. Rewire `windows_service_main` so the SCM control handler calls `StopSignal::signal` (replacing the 200 ms poll of the atomic) and the worker thread is joined before reporting Stopped.

- [ ] **Step 3: RED (admin CLI)** — `crates/ffinder-app/tests/admin_cli.rs`:

```rust
use ffinder_app::{AdminCommand, parse_admin_command};

#[test]
fn admin_shutdown_parses_with_default_and_explicit_pipe() {
    assert_eq!(
        parse_admin_command(&["shutdown".to_string()]).expect("parse"),
        AdminCommand::Shutdown { pipe: "ffinder-service".to_string() }
    );
    assert_eq!(
        parse_admin_command(&[
            "shutdown".to_string(),
            "--pipe".to_string(),
            "ffinder-test-x".to_string()
        ])
        .expect("parse"),
        AdminCommand::Shutdown { pipe: "ffinder-test-x".to_string() }
    );
}

#[test]
fn unknown_admin_command_is_a_usage_error() {
    assert!(parse_admin_command(&["frobnicate".to_string()]).is_err());
}
```

Run → FAIL.

- [ ] **Step 4: GREEN** — in `ffinder-app/src/lib.rs`:

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdminCommand {
    Shutdown { pipe: String },
    // Service/startup variants land in Milestone 6.
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminUsageError(pub String);

pub fn parse_admin_command(args: &[String]) -> Result<AdminCommand, AdminUsageError> { /* ... */ }
```

Implement `run_admin_command(AdminCommand) -> i32` (exit 0 accepted, 6 permission denied, 3 unavailable, matching CLI exit-code table) using `NamedPipeTransport::send_request` with `IpcRequest::Shutdown`; wire into `main.rs` `AppRole::Admin` arm.

- [ ] **Step 5: Verify + commit**

```powershell
rustup run stable cargo test -p ffinder-service-host --test serve
rustup run stable cargo test -p ffinder-app
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
git add -A; git commit -m "feat: wire authorized shutdown through service host, SCM handler, and admin CLI"
```

---

## Milestone 3 — Autonomous service runtime

> **Status: COMPLETE** (2026-07-22, commit `df8cbd1` + stop-race fix in `7ee7130`). `ThreadedFolderWatcherRuntime` (per-root threads, channel-drained nonblocking poll, offline retry/reopen, CancelSynchronousIo stop retried until worker exit confirmation), `serve_until_stopped_with_tick`, `run_service_host_autonomous` (startup forced reconcile, per-root watcher hosting, wall-clock scheduled reconciliation), console + SCM roles on the autonomous loop. Task 3.2 was a no-op: the gate already accepted `Nonblocking` with an existing pinning test. Live test proves watcher-path indexing (file created after service up) and restart recovery.

### Task 3.1: Thread-hosted nonblocking watcher adapter

**Files:**
- Modify: `crates/daemon/src/lib.rs` (watcher section lines ~229–484)
- Test: `crates/daemon/tests/folder_watch_runtime.rs`

- [ ] **Step 1: Write the failing tests**:

```rust
#[test]
fn threaded_watcher_poll_once_returns_immediately_when_no_events() {
    let runtime = ThreadedFolderWatcherRuntime::new(vec![]);
    let started = std::time::Instant::now();
    let events = runtime.poll_available_events(16);
    assert!(events.is_empty());
    assert!(started.elapsed() < std::time::Duration::from_millis(100));
}

#[cfg(windows)]
#[test]
fn threaded_watcher_delivers_create_events_from_live_directory() {
    let dir = std::env::temp_dir().join(format!("ffinder-threaded-watch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp root");
    let runtime = ThreadedFolderWatcherRuntime::start_for_roots(vec![
        (FolderRootId::new("tw1").expect("root id"), dir.clone()),
    ])
    .expect("start watcher threads");
    std::fs::write(dir.join("created.txt"), b"x").expect("create file");
    let events = wait_for_events(&runtime, std::time::Duration::from_secs(5));
    assert!(events.iter().any(|event| {
        event.kind() == FolderRootWatchEventKind::Created
    }));
    runtime.stop();
    std::fs::remove_dir_all(&dir).ok();
}
```

Adapt `FolderRootId` construction and event accessors to the existing daemon test helpers in `folder_watch_runtime.rs` (they already build roots/events for `WindowsFolderWatcherRuntime`); `wait_for_events` is a small local helper polling `poll_available_events` in a loop with 50 ms sleeps.

- [ ] **Step 2: Run to verify it fails** — `rustup run stable cargo test -p ffinder-daemon --test folder_watch_runtime threaded` → FAIL.

- [ ] **Step 3: Implement `ThreadedFolderWatcherRuntime`**: per root, spawn a named thread owning a `WindowsFolderWatcherRuntime` (existing blocking single-shot poll) in a loop, forwarding each event batch into an `std::sync::mpsc::Sender<FolderWatcherEvent>`; struct holds the `Receiver`, `JoinHandle`s, and an `Arc<AtomicBool>` stop flag checked between polls. `poll_available_events(max)` = `try_recv` up to `max`. `stop()` sets the flag; watcher threads also exit when the root handle poll errors (existing Offline synthesis still flows through as an event). Implement `FolderWatcherRuntime` (`poll_once`) on it so `dispatch_folder_watcher_poll_once` works unchanged, and report `FolderWatcherExecutionModel::NonBlocking` (reuse the exact existing enum variant name — check `crates/ffinder-service-host/src/lib.rs:193`).

- [ ] **Step 4: Run** — focused tests PASS; full daemon suite PASS. **Step 5: Commit** — `git commit -am "feat: add thread-hosted nonblocking folder watcher runtime"`

### Task 3.2: Autonomous startup gate accepts the threaded watcher

**Files:**
- Modify: `crates/ffinder-service-host/src/lib.rs` (`plan_folder_runtime_startup` lines ~255–286)
- Test: `crates/ffinder-service-host/tests/folder_runtime_policy.rs`

- [ ] **Step 1: RED** — add test: `autonomous_mode_accepts_nonblocking_watcher_with_configured_roots` asserting `plan_folder_runtime_startup(Autonomous, roots_configured = true, FolderWatcherExecutionModel::NonBlocking)` returns a plan with `starts_watcher_automatically()` and `starts_scheduler_automatically()` both true (mirror the argument shapes of the existing 6 tests). Run → FAIL if current logic still rejects (if it already passes, keep the test as pinning coverage and note no code change needed).

- [ ] **Step 2: GREEN** — adjust the gate only if needed; existing blocking-adapter rejection tests must stay green.

- [ ] **Step 3: Commit** — `git commit -am "test: pin autonomous startup gate acceptance of nonblocking watcher"`

### Task 3.3: Wall-clock reconciliation + autonomous service loop

**Files:**
- Modify: `crates/ffinder-service-host/src/lib.rs` (new `run_service_host_autonomous`)
- Modify: `crates/daemon/src/lib.rs` (clock-driven tick helper)
- Test: `crates/ffinder-service-host/tests/autonomous_runtime.rs` (new)

- [ ] **Step 1: RED** — new test file `autonomous_runtime.rs`:

```rust
#[cfg(windows)]
#[test]
fn autonomous_service_indexes_newly_created_files_and_recovers_on_restart() {
    // 1. temp folder root + folder-roots config file listing it
    // 2. start run_service_host_autonomous(config, policy, AutonomousLimits::for_tests())
    //    on a unique test pipe in a thread
    // 3. create a file in the root; poll Search over IPC until the file appears
    //    (timeout 15 s) — proves watcher + reconcile incorporate new files
    // 4. send authorized Shutdown; join
    // 5. create a second file while stopped; restart the autonomous host;
    //    poll Search until the second file appears — proves restart recovery
    //    via startup forced reconcile
    // 6. shutdown + cleanup
}
```

Write the body concretely using: config-file format helpers from `ffinder-folder-index` (`FolderRootConfigStore`), IPC client mechanics from existing `serve.rs` tests, and `IpcRequest::Search` shapes from `named_pipe_transport.rs`. `AutonomousLimits::for_tests()` uses a 250 ms tick interval and small per-tick event/root limits. Run → FAIL (API missing).

- [ ] **Step 2: GREEN — implement `run_service_host_autonomous`**:

```rust
pub struct AutonomousLimits {
    pub tick_interval: std::time::Duration,
    pub tick_limits: FolderRuntimeTickLimits,
    pub reconcile_interval_ticks: u64,
}

pub fn run_service_host_autonomous(
    config: ServiceHostConfig,
    policy: ffinder_ipc::ShutdownPolicy,
    limits: AutonomousLimits,
) -> Result<ServiceHostReport, ServiceHostError>
```

Behavior: build `ServiceCore::with_folder_root_config_file`; start `ThreadedFolderWatcherRuntime::start_for_roots` from the configured roots; schedule an initial forced `FolderRootReconcile { force: true }` for every root (restart recovery); loop { wait for pipe connect OR stop OR tick timeout (`WaitForMultipleObjects` with `limits.tick_interval` as the wait timeout on the overlapped accept — extend `serve_until_stopped` with a `tick: impl FnMut(&mut ServiceCore)` callback invoked on timeout); tick = drain watcher events via `dispatch_folder_watcher_poll_once` + advance `FolderReconciliationScheduler` (tick counter derived from elapsed intervals) }. On stop: `runtime.stop()`, join threads, return report. Console `service` role and `--windows-service` role both switch to this loop; `--request-limit` keeps the old bounded dev loop for tests (unchanged behavior when the flag is present).

- [ ] **Step 3: Run** — focused autonomous test PASS (allow generous timeouts; it is a live Windows test), then full verifier. **Step 4: Commit** — `git commit -am "feat: autonomous service runtime with watcher hosting, wall-clock reconciliation, and restart recovery"`

---

## Milestone 4 — Tray role

> **Status: COMPLETE** (2026-07-22, commits `8a5abb1` tray controller, `3d91ad2` single instance, `7ee7130` tray shell + tray app + service-install query). Tray icon FFI, HUD-in-tray with hide-on-close, single-instance activation, background status probes, portable child supervision, elevation helpers. Tray icon interaction itself is deferred to the manual/VM smoke (Milestone 8) per plan.

### Task 4.1: Tray controller state machine (pure logic)

**Files:**
- Create: `crates/ffinder-app/src/tray.rs` (`mod tray` in lib.rs)
- Test: `crates/ffinder-app/tests/tray_controller.rs`

- [ ] **Step 1: RED** — write tests against a fake shell:

```rust
use ffinder_app::tray::{
    ServiceState, TrayAction, TrayController, TrayEvent, TrayMenuItem,
};

#[test]
fn menu_reflects_service_state() {
    let mut controller = TrayController::new();
    controller.observe_service_state(ServiceState::Running { generation: 4 });
    let menu = controller.menu();
    assert!(menu.contains(&TrayMenuItem::ShowHud));
    assert!(menu.contains(&TrayMenuItem::ShutDownServer));
    assert!(!menu.contains(&TrayMenuItem::StartService));

    controller.observe_service_state(ServiceState::Unavailable);
    assert!(controller.menu().contains(&TrayMenuItem::StartService));
}

#[test]
fn hud_close_hides_but_never_exits() {
    let mut controller = TrayController::new();
    let actions = controller.handle_event(TrayEvent::HudCloseRequested);
    assert_eq!(actions, vec![TrayAction::HideHud]);
}

#[test]
fn supervision_restarts_portable_child_with_bounded_backoff() {
    let mut controller = TrayController::new_portable();
    let first = controller.handle_event(TrayEvent::ChildServiceExited);
    assert_eq!(first, vec![TrayAction::SpawnServiceAfter(std::time::Duration::from_secs(1))]);
    let second = controller.handle_event(TrayEvent::ChildServiceExited);
    assert_eq!(second, vec![TrayAction::SpawnServiceAfter(std::time::Duration::from_secs(2))]);
    for _ in 0..10 {
        controller.handle_event(TrayEvent::ChildServiceExited);
    }
    let capped = controller.handle_event(TrayEvent::ChildServiceExited);
    assert_eq!(capped, vec![TrayAction::SpawnServiceAfter(std::time::Duration::from_secs(60))]);
}

#[test]
fn shutdown_in_installed_mode_elevates_and_in_portable_mode_sends_ipc() {
    let mut installed = TrayController::new_installed();
    assert_eq!(
        installed.handle_event(TrayEvent::MenuSelected(TrayMenuItem::ShutDownServer)),
        vec![TrayAction::RunElevatedAdminShutdown]
    );
    let mut portable = TrayController::new_portable();
    assert_eq!(
        portable.handle_event(TrayEvent::MenuSelected(TrayMenuItem::ShutDownServer)),
        vec![TrayAction::SendIpcShutdown]
    );
}
```

- [ ] **Step 2: Run to verify it fails**, then **Step 3: implement** `tray.rs`: enums `ServiceState { Running { generation: u64 }, Unavailable, Restarting, ShuttingDown }`, `TrayMenuItem { ShowHud, HideHud, RefreshReconnect, ServiceStatusLabel, StartService, RestartService, ShutDownServer, ExitTray }`, `TrayEvent { IconClicked, MenuSelected(TrayMenuItem), HudCloseRequested, ChildServiceExited, StatusPollCompleted(ServiceState) }`, `TrayAction { ShowHud, HideHud, PollStatus, SpawnServiceAfter(Duration), RunElevatedAdminShutdown, RunElevatedServiceStart, SendIpcShutdown, ExitTray }`. Backoff: doubling from 1 s capped at 60 s, reset on `StatusPollCompleted(Running)`. Pure `struct TrayController` — no FFI, no threads.

- [ ] **Step 4: Run tests → PASS.** **Step 5: Commit** — `git commit -am "feat: add pure tray controller state machine with supervision backoff"`

### Task 4.2: Win32 tray shell + single instance

**Files:**
- Create: `crates/ffinder-app/src/tray_shell.rs` (`#[cfg(windows)]`)
- Create: `crates/ffinder-app/src/single_instance.rs`
- Test: `crates/ffinder-app/tests/single_instance.rs`

- [ ] **Step 1: RED (single instance)**:

```rust
#[cfg(windows)]
#[test]
fn second_instance_detects_first_and_can_signal_show_hud() {
    let name = format!("ffinder-test-instance-{}", std::process::id());
    let first = ffinder_app::single_instance::SingleInstance::acquire(&name).expect("acquire");
    assert!(first.is_primary());
    let second = ffinder_app::single_instance::SingleInstance::acquire(&name).expect("acquire second");
    assert!(!second.is_primary());
    second.signal_show_hud().expect("signal");
    assert!(first.take_show_hud_signal(std::time::Duration::from_secs(2)));
}
```

- [ ] **Step 2: GREEN** — `single_instance.rs`: `CreateMutexW` on `Local\<name>-mutex` (`GetLastError() == ERROR_ALREADY_EXISTS` → not primary) + `CreateEventW` auto-reset on `Local\<name>-show` ; `signal_show_hud` = `SetEvent`; `take_show_hud_signal` = `WaitForSingleObject` with timeout. RAII handle close. FFI declared in a private `mod instance_sys`. Production name: `FFinder-Tray-SingleInstance`.

- [ ] **Step 3: Tray shell (manual-verification component, no unit test)** — `tray_shell.rs`: register hidden window class `FFinderTrayWindow`; `Shell_NotifyIconW(NIM_ADD)` with `NOTIFYICONDATAW` (callback message `WM_APP + 1`, tooltip "FFinder"); window proc translates icon left-click → `TrayEvent::IconClicked`, right-click → build popup from `TrayController::menu()` via `CreatePopupMenu`/`AppendMenuW`/`TrackPopupMenu(TPM_RETURNCMD)` → `TrayEvent::MenuSelected`; runs `GetMessageW` loop on a dedicated thread; events flow through `std::sync::mpsc` to the app loop; `NIM_DELETE` on drop. All FFI in private `mod tray_sys` with an ADR reference comment (ADR added in Milestone 7). Icon: use `LoadIconW(null, IDI_APPLICATION)` for now — original icon asset is a packaging nicety, not a blocker.

- [ ] **Step 4: Executor of actions** — in `tray.rs` (windows-gated impl block or separate `tray_actions.rs`): `SpawnServiceAfter` → `std::process::Command::new(std::env::current_exe()?)` with args `["service"]` spawned detached after the delay (delay handled by the app loop timer, not a sleep on the UI thread); `RunElevatedAdminShutdown` → `ShellExecuteW(verb = "runas", current_exe, "admin shutdown")`; `RunElevatedServiceStart` → `ShellExecuteW("runas", current_exe, "admin service start")`; `SendIpcShutdown` → `NamedPipeTransport::send_request(IpcRequest::Shutdown)`; `PollStatus` → `IpcRequest::Status` mapped to `ServiceState`.

- [ ] **Step 5: Verify + commit** — single-instance test PASS, clippy clean, full verifier PASS. Manual sanity on the dev box: `target/stable-msvc/debug/ffinder.exe tray` shows an icon whose menu opens (record observation in commit message body). `git commit -am "feat: add Win32 tray shell, single-instance guard, and tray action executor"`

### Task 4.3: HUD-in-tray-process eframe integration

**Files:**
- Modify: `crates/ffinder-app/src/main.rs` (`AppRole::Tray` arm)
- Create: `crates/ffinder-app/src/tray_app.rs`
- Modify: `crates/ffinder-gui/src/lib.rs` (expose `FFinderGuiApp` hooks: `set_visible_request`, reuse of `FFinderGuiState`)

- [ ] **Step 1: Implement `tray_app.rs`** — `run_tray_app()`: acquire `SingleInstance` (non-primary → `signal_show_hud`, exit 0); spawn tray shell thread; run `eframe::run_native("FFinder", options, ...)` with an app wrapper around `FFinderGuiApp` that each frame (a) drains the tray event channel through `TrayController`, executes returned `TrayAction`s, (b) intercepts close: if `ctx.input(|i| i.viewport().close_requested())` → `ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose)` + `ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false))`, (c) applies ShowHud → `Visible(true)` + `Focus`, (d) checks `take_show_hud_signal(Duration::ZERO)` from the secondary-instance event, (e) schedules `ctx.request_repaint_after(Duration::from_millis(500))` so tray events are consumed while hidden. Start with the viewport hidden (`NativeOptions.viewport = egui::ViewportBuilder::default().with_visible(false)`) — tray-first startup.

- [ ] **Step 2: Wire `AppRole::Tray`** in `main.rs` to `run_tray_app()` (replacing the Milestone-1 placeholder).

- [ ] **Step 3: Verify** — full verifier PASS (eframe integration itself is exercised in the VM smoke; the controller logic is already unit-tested). Manual dev-box check: tray icon appears, Show HUD shows window, close hides it, icon persists, second `ffinder tray` invocation surfaces the HUD and exits.

- [ ] **Step 4: Commit** — `git commit -am "feat: host HUD inside tray process with hide-on-close and single-instance activation"`

---

## Milestone 5 — HUD connection states

> **Status: COMPLETE** (2026-07-22, commit `1c45444`). ConnectionState machine, doubling retry backoff with reset, actions_enabled gating, connection banner, auto-retry loop replacing click-to-retry.

### Task 5.1: Connection-state machine in `FFinderGuiState`

**Files:**
- Modify: `crates/ffinder-gui/src/lib.rs` (`FFinderGuiState` lines ~157+, `map_transport_error` lines ~775–782, panel rendering)
- Test: `crates/ffinder-gui/tests/gui_state.rs`

- [ ] **Step 1: RED**:

```rust
#[test]
fn transport_failure_enters_disconnected_and_schedules_retry() {
    let mut state = FFinderGuiState::new();
    let mut failing = FakeClient::always_unavailable(); // reuse existing fake-client helpers in gui_state.rs
    state.refresh_status(&mut failing);
    assert_eq!(state.connection_state(), ConnectionState::Disconnected);
    assert!(state.retry_due(std::time::Duration::from_secs(3)));
}

#[test]
fn successful_status_returns_to_connected_and_resets_backoff() {
    let mut state = FFinderGuiState::new();
    let mut failing = FakeClient::always_unavailable();
    state.refresh_status(&mut failing);
    let mut healthy = FakeClient::healthy(); // existing helper
    state.refresh_status(&mut healthy);
    assert_eq!(state.connection_state(), ConnectionState::Connected);
}

#[test]
fn rebuild_required_health_maps_to_rebuilding_banner() {
    // Use the existing rebuild-required fake status fixture from gui_state.rs;
    // assert connection_state() == ConnectionState::Rebuilding.
}

#[test]
fn actions_are_disabled_while_disconnected() {
    let mut state = FFinderGuiState::new();
    let mut failing = FakeClient::always_unavailable();
    state.refresh_status(&mut failing);
    assert!(!state.actions_enabled());
}
```

Adapt fake-client construction to the actual helpers already present in `gui_state.rs` (13 existing tests use them).

- [ ] **Step 2: Run → FAIL.** **Step 3: Implement**: `ConnectionState { Connected, Disconnected, Connecting, Rebuilding, ShuttingDown }`; transport `ServiceUnavailable` → `Disconnected` with doubling retry backoff (1 s → 30 s cap) tracked as attempt count + `retry_due(elapsed)`; success resets; existing `ServiceHealth::RebuildRequired` maps to `Rebuilding`; `actions_enabled()` = `Connected || Rebuilding`. Render a banner line in the panel code (top of the existing panel draw) with the state text; `retry_due` is polled by both `gui` and tray app loops which then call `refresh_status`.

- [ ] **Step 4: Run** — full `gui_state` suite PASS. **Step 5: Commit** — `git commit -am "feat: add HUD connection-state machine with auto-retry backoff and disabled actions"`

---

## Milestone 6 — Admin lifecycle + startup registration

> **Status: COMPLETE** (2026-07-22, commit `e573399`). ServiceStartMode with --auto-start install mapping to SERVICE_AUTO_START, admin service install/uninstall/start/stop via the SCM adapter with access-denied → exit 6, admin startup enable/disable/status over the HKCU Run value with injectable-name registry round-trip test. Live elevated install/uninstall remains covered by the ignored SCM smoke + Milestone 8 VM checklist.

### Task 6.1: `admin service` commands with `--auto-start`

**Files:**
- Modify: `crates/ffinder-service-host/src/lib.rs` (`ServiceLifecycleAction` line ~463, `plan_service_lifecycle_action` lines ~621–639, `WindowsServiceManager` install lines ~662–693)
- Modify: `crates/ffinder-app/src/lib.rs` (`AdminCommand` variants + parse + run)
- Test: `crates/ffinder-service-host/tests/lifecycle_plan.rs`, `crates/ffinder-app/tests/admin_cli.rs`

- [ ] **Step 1: RED (lifecycle plan)** — extend `lifecycle_plan.rs`:

```rust
#[test]
fn install_plan_carries_auto_start_mode() {
    let plan = plan_service_lifecycle_action(
        ServiceLifecycleAction::Install { start_mode: ServiceStartMode::Auto },
        /* absolute exe + config args exactly as existing tests pass them */
    )
    .expect("plan");
    assert_eq!(plan.start_mode(), ServiceStartMode::Auto);
}
```

Where `ServiceStartMode { Demand, Auto }`, default `Demand` (existing 4 tests must keep passing — make `Install` struct-variant migration mechanical across call sites). Run → FAIL.

- [ ] **Step 2: GREEN** — add `ServiceStartMode`, thread through plan; `WindowsServiceManager` install maps `Auto` → `SERVICE_AUTO_START (0x2)`, `Demand` → existing `SERVICE_DEMAND_START (0x3)`.

- [ ] **Step 3: RED (admin parse)** — extend `admin_cli.rs`:

```rust
#[test]
fn admin_service_commands_parse() {
    assert_eq!(
        parse_admin_command(&s(&["service", "install", "--auto-start"])).expect("parse"),
        AdminCommand::ServiceInstall { auto_start: true }
    );
    assert_eq!(
        parse_admin_command(&s(&["service", "install"])).expect("parse"),
        AdminCommand::ServiceInstall { auto_start: false }
    );
    for (verb, expected) in [
        ("uninstall", AdminCommand::ServiceUninstall),
        ("start", AdminCommand::ServiceStart),
        ("stop", AdminCommand::ServiceStop),
    ] {
        assert_eq!(parse_admin_command(&s(&["service", verb])).expect("parse"), expected);
    }
}
```

(`s` = str→String helper.) Run → FAIL, then **GREEN**: add variants; `run_admin_command` builds a `ServiceLifecyclePlan` from `std::env::current_exe()` + `default_folder_root_config_path()` and executes through the `ServiceManager` trait (`WindowsServiceManager`); non-elevated failure surfaces the mapped Win32 access-denied error with exit 6.

- [ ] **Step 4: Live check** — the existing ignored `live_windows_service_manager_install_uninstall_smoke` in `scm_adapter.rs` stays the elevated proof; run focused non-ignored suites + full verifier. **Commit** — `git commit -am "feat: add admin service lifecycle commands with auto-start install mode"`

### Task 6.2: `admin startup` HKCU Run registration

**Files:**
- Create: `crates/ffinder-app/src/startup_registry.rs`
- Test: `crates/ffinder-app/tests/startup_registry.rs`

- [ ] **Step 1: RED**:

```rust
#[cfg(windows)]
#[test]
fn startup_enable_disable_status_round_trip_under_test_value_name() {
    let value_name = format!("FFinderTrayTest{}", std::process::id());
    let registry = ffinder_app::startup_registry::StartupRegistry::for_value_name(&value_name);
    registry.disable().expect("clean slate");
    assert!(!registry.status().expect("status"));
    registry.enable("C:\\fake\\ffinder.exe").expect("enable");
    assert!(registry.status().expect("status"));
    registry.disable().expect("disable");
    assert!(!registry.status().expect("status"));
}
```

Run → FAIL.

- [ ] **Step 2: GREEN** — `startup_registry.rs`: `RegOpenKeyExW(HKEY_CURRENT_USER, "Software\\Microsoft\\Windows\\CurrentVersion\\Run")`, `RegSetValueExW(REG_SZ, "\"<exe>\" tray")`, `RegQueryValueExW`, `RegDeleteValueW` (missing value on delete/query is Ok(false), not an error). Production value name `FFinderTray`; injectable value name keeps the test isolated in the real per-user hive (writing a test value to HKCU Run and deleting it is safe and self-cleaning). FFI in private `mod registry_sys` (advapi32).

- [ ] **Step 3: Parse + run wiring** — add `AdminCommand::StartupEnable | StartupDisable | StartupStatus` with parse tests in `admin_cli.rs` (same pattern as Task 6.1 Step 3); `run_admin_command` uses `StartupRegistry::for_value_name("FFinderTray")` and `std::env::current_exe()`.

- [ ] **Step 4: Verify + commit** — focused tests + full verifier PASS. `git commit -am "feat: add per-user tray startup registration via HKCU Run"`

---

## Milestone 7 — Documentation

> **Status: COMPLETE** (2026-07-22, commit `fdb1cac`). New `docs/35_unified_app_shell.md` + ADR 0005; admin/user/CLI/GUI/troubleshooting/security/known-limitations/release-distribution/alpha-checklist/remaining-work docs and both README indexes updated. Cross-reference sweep clean; `test-scm-smoke.ps1` and `test-release-packaging.ps1` doc assertions green.

### Task 7.1: Docs pass

**Files:**
- Create: `docs/35_unified_app_shell.md` (roles, dispatch table, tray menu, HUD lifecycle, shutdown authorization, startup registration, portable vs installed matrix, failure-handling table from spec §12)
- Create: `docs/adr/0005-tray-session-and-shutdown-boundary.md` (Session 0 constraint; tray/single-instance/registry FFI boundary; shutdown token checks; alternatives considered)
- Modify: `README.md`, `docs/README.md` (index row for 35 + ADR), `docs/18_cli_reference.md` (service/tray/gui/admin subcommands), `docs/19_gui_mvp.md` (tray/HUD/connection states), `docs/21_user_guide.md`, `docs/22_admin_guide.md` (install --auto-start, startup enable, shutdown paths), `docs/23_troubleshooting.md` (tray missing, shutdown denied, service won't start, reconnect behavior), `docs/25_security_model.md` (Shutdown authorization; pipe SDDL unchanged), `docs/26_known_limitations.md` (remove tray/startup gaps; keep deferred list from spec §13), `docs/15_release_distribution.md` (single-binary package)

- [ ] **Step 1: Write all docs.** Keep clean-room policy: original wording, no other product's names/assets.
- [ ] **Step 2: Cross-reference check** — `rtk rg -n "ffinder-gui.exe|ffinder-service-host.exe" docs README.md` → remaining hits only in historical/changelog context; fix current-behavior claims.
- [ ] **Step 3: Verify + commit** — `rtk git diff --check`, full verifier, `git commit -am "docs: document unified application shell, tray, admin commands, and ADR 0005"`

---

## Milestone 8 — Packaging build + VM smoke

> **Status: LOCAL PARTS COMPLETE; VM SMOKE PENDING (user-gated).** Task 8.0 done in `6ffb9d9` (raw-argument sc.exe create with C-runtime escaper + functional test; staging-dir packaging assertions). Task 8.1 local evidence (2026-07-22): `package-release.ps1 -Version 0.5.0-unified -NoMsi` produced a single-binary zip (bin/ffinder.exe + 6 MSVC DLLs, correct metadata rows); real dry-run smoke evidence written under `artifacts/scm-smoke/run-20260722T191511918Z-*`; live release-exe end-to-end on this machine passed: portable service start on default pipe, health=ready, file created after startup searchable within seconds (after the `c89dbc0` prompt-reconcile fix this run surfaced), `ffinder admin shutdown` exit 0 with service exit, usage/unavailable exit codes 2/3 confirmed. REMAINING: the elevated clean-VM checklist in `docs/24_alpha_release_checklist.md` (install --auto-start, reboot auto-start, tray icon interaction, HUD lifecycle, denied non-elevated shutdown, uninstall cleanup) on the preserved `FFinder-SCM-Smoke-20260721` VM — requires the user's elevated environment.

### Task 8.0: Smoke-runner quoting hardening (added from Task 1.4 review)

Pre-existing defect deferred from the Task 1.4 code review: `scripts/invoke-scm-smoke.ps1` passes the pre-quoted `binPath=` composite value through PowerShell native argument splatting (`& $FilePath @Arguments`), which re-quotes and corrupts the command line when the staged executable/config path contains a space (empirically verified). The Rust production install path (`CreateServiceW`) is NOT affected. Before the Milestone 8 VM smoke: either (a) build the `sc.exe create` invocation via `ProcessStartInfo` with a single raw argument string, or (b) add a space-containing path to the `test-scm-smoke.ps1` fixture matrix and fix until green. Also add the staging-dir `Assert-FileNotExists` defense in `test-release-packaging.ps1` flagged in the same review.

### Task 8.1: Release build + evidence

- [ ] **Step 1: Build package** — `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\package-release.ps1 -Version 0.5.0-unified -NoMsi -OutputDirectory <temp>` → zip with single `bin/ffinder.exe` + DLLs; `scripts/test-release-packaging.ps1` PASS.
- [ ] **Step 2: Dry-run smoke** — `scripts/invoke-scm-smoke.ps1` (dry-run) PASS with new binPath.
- [ ] **Step 3: VM smoke (elevated, preserved VM `FFinder-SCM-Smoke-20260721`)** — checklist, each step recorded in JSON+Markdown evidence under `artifacts/scm-smoke/`:
  1. `ffinder admin service install --auto-start` (elevated) → service created, RUNNING after start.
  2. `ffinder tray` as the logged-in user → icon appears; Show HUD; search returns rows.
  3. Close HUD → tray persists; `sc query FFinderService` still RUNNING.
  4. Create + modify files under a configured root → visible in HUD search within the reconcile interval.
  5. `sc stop FFinderService` + restart → HUD reconnects (banner cycle Disconnected → Connected).
  6. Tray "Shut down server" → UAC prompt → service STOPPED; non-elevated `ffinder admin shutdown` alone → permission denied (negative evidence).
  7. Restart service → files created during downtime appear (restart recovery).
  8. `ffinder admin startup enable` → HKCU Run value present; reboot VM → tray auto-starts; service auto-started.
  9. `ffinder admin service uninstall` + `admin startup disable` → clean removal evidence.
- [ ] **Step 4: Update `project-progress/Progress.md` + Obsidian notes with evidence; commit.**

No completion claim without Step 3 evidence.

---

## Final verification (every milestone boundary)

```powershell
rtk cargo fmt --all
rtk git diff --check
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-scm-smoke.ps1
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-release-packaging.ps1
```
