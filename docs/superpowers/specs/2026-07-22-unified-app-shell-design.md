# Unified Application Shell Design

- Date: 2026-07-22
- Status: Approved (brainstorm completed with user; decisions recorded below)
- Scope: evolve FFinder into one primary executable containing a background service role and a per-user tray/UI role, connected through the existing named-pipe IPC boundary.

## 1. Problem

FFinder currently ships three binaries: `ffinder.exe` (CLI client), `ffinder-gui.exe` (plain eframe window), and `ffinder-service-host.exe` (console host with a `--windows-service` SCM mode). There is no tray icon, no HUD lifecycle, no startup registration, no authorized shutdown request, and the shipped service host does not autonomously watch folder roots (the `Autonomous` startup mode fails closed because the only watcher adapter is synchronous).

The product goal is a single-executable Windows application where:

- a background service owns indexing, file monitoring, new-file detection, reconciliation, and search serving, independent of any visible UI;
- a per-user tray provides show/hide of a searchable HUD, service status, start/restart, and explicit authorized server shutdown;
- closing the HUD never stops the tray or the service;
- both roles can be registered for startup;
- packaging produces one primary executable.

## 2. Windows constraint

A Windows service runs in Session 0 and cannot safely own visible tray icons or windows. Therefore the design is **one binary with separate role processes**: the service role and the per-user tray/UI role run as separate processes and communicate only through the existing local named-pipe IPC boundary. No privileged UI exists inside the service process.

## 3. Decisions (user-confirmed 2026-07-22)

1. **Full merge.** One `ffinder.exe` carries all roles. Existing CLI verbs remain the default dispatch path, byte-compatible in behavior and exit codes. The `ffinder-gui` and `ffinder-service-host` `[[bin]]` targets are removed; their library crates remain and are reused.
2. **Shutdown authorization.** A new IPC `Shutdown` request, authorized server-side against the impersonated client token, plus the SCM stop path for installed services.
3. **Portable fallback.** When no installed service exists, the tray spawns the service role as an ordinary user process and supervises it. Full function without elevation; the user-process service ends at logoff.
4. **HUD model.** The HUD lives inside the tray process. Window close hides the viewport; state is preserved; the tray re-shows it instantly.

## 4. Role selection (one executable)

A new crate `crates/ffinder-app` owns the single `ffinder` binary. The `[[bin]]` moves out of `ffinder-cli`; `ffinder-gui` and `ffinder-service-host` become lib-only. Dispatch is on the first argument:

| Invocation | Role |
|---|---|
| `ffinder service [--pipe S] [--folder-root-config P] [--request-limit N] [--windows-service]` | Background service role. Console mode is the portable user process; `--windows-service` enters the SCM dispatcher. SCM binPath: `"<exe>" service --windows-service --folder-root-config "<cfg>"`. |
| `ffinder tray` | Per-user tray + in-process HUD. |
| `ffinder gui` | Plain window, previous `ffinder-gui` behavior (compatibility/diagnostics). |
| `ffinder admin service install\|uninstall\|start\|stop [--auto-start]` | Elevated service lifecycle management. |
| `ffinder admin startup enable\|disable\|status` | Per-user login startup registration for the tray. |
| `ffinder admin shutdown [--pipe S]` | Sends the authorized IPC Shutdown request (used directly and as the tray's elevation helper). |
| anything else | Existing `ffinder_cli::run` path, unchanged (search, status, folders, diagnostics, profile, scan, ...; exit codes 0–7 preserved). |

Reserved-word collision guard: `service`, `tray`, `gui`, and `admin` do not collide with any existing CLI verb (verified against `CliCommand`).

## 5. Pipe name unification

Current defaults diverge: service host uses `ffinder-prod`; GUI and CLI use `ffinder-service`. This design approves unifying the default segment to **`ffinder-service`** everywhere. `--pipe` overrides remain. This is a documented compatibility change to the service host default only; no released installer depends on it.

## 6. IPC changes (`crates/ipc`)

- `CURRENT_PROTOCOL_VERSION` becomes 2. The server negotiates the range 1–2 through the existing `Negotiate { min, max }` request; version-1 clients keep working.
- New request `IpcRequest::Shutdown` (request tag 12, response tag 112). Response reports accepted/denied with a structured reason.
- **Authorization.** The server already captures the true client identity via `ImpersonateNamedPipeClient`. Shutdown authorization uses that impersonation token:
  - **Installed (SCM) mode:** the client token must be a member of BUILTIN\Administrators (`CheckTokenMembership` on the impersonation token). UAC-filtered admin tokens fail this check by design; the tray therefore invokes the elevation helper `ffinder admin shutdown` via `ShellExecuteW` with the `runas` verb, and the UAC prompt is the user-facing authorization gate.
  - **Portable user-process mode:** the client SID must equal the service process owner SID (same user).
  - All other requests keep their current authorization posture; hardening beyond Shutdown is out of scope (deferred, see §13).
- **Interruptible serving.** The blocking `ConnectNamedPipe` accept is replaced by an OVERLAPPED connect waiting on `WaitForMultipleObjects(stop_event, connect_event)`. A stop event is signaled by (a) the SCM control handler on `SERVICE_CONTROL_STOP`/`SHUTDOWN`, and (b) an accepted `Shutdown` request. This fixes the current unjoined worker thread and gives a graceful stop contract: finish the in-flight request, stop accepting, flush state, exit.

## 7. Service runtime: autonomous monitoring

The existing `FolderRuntimeStartupMode::Autonomous` gate fails closed until a nonblocking watcher exists. This design supplies it:

- **Thread-hosted watcher adapter.** One dedicated thread per configured root runs the existing blocking `ReadDirectoryChangesW` loop and forwards parsed events (existing `parse_file_notify_information` and `FolderRootWatchEventKind`) through an mpsc channel. The adapter's `poll_once` drains the channel without blocking, satisfying the gate.
- **Service main loop.** Interruptible pipe accept plus a periodic tick that (a) drains watcher events through the existing `dispatch_folder_watcher_poll_once` path, (b) advances `FolderReconciliationScheduler` on wall-clock-derived ticks, and (c) observes the stop event.
- **Event semantics (unchanged, now hosted):** create/modify/rename/delete events mark the root stale; reconciliation rescans incorporate the changes. Buffer overflow forces reconciliation of the root. Watcher errors mark the root offline; offline roots are retried with backoff and reconciled on recovery.
- **Restart recovery.** On start the service loads `folder-roots.ffroots`, restarts watcher threads, and schedules a forced reconcile of every root, so events missed while stopped are recovered.
- The USN volume live-replay path is unchanged by this spec.

## 8. Tray role

- **Implementation.** Hand-rolled Win32 FFI consistent with repository policy (no external Windows crates): a hidden message window plus `Shell_NotifyIconW`, a taskbar-created callback message, and `TrackPopupMenu`. The tray runs on its own thread and exchanges commands/state with the eframe loop via channels plus `egui::Context::request_repaint`.
- **Menu:** Show/Hide HUD · Refresh/Reconnect · Service status (dynamic text) · Start/Restart service · Shut down server · Exit tray.
- **Service supervision.**
  - Locate: probe the pipe with `Status` (existing transport retry).
  - Start: if an installed `FFinderService` exists and is stopped, start it through the elevation helper (`ShellExecuteW` `runas` → `ffinder admin service start`), because `SERVICE_START` is administrator-gated by default. If no installed service exists, spawn `ffinder service` as a child user process, hold the handle, and restart with bounded backoff on unexpected exit.
  - Monitor/reconnect: periodic status poll with backoff; state drives menu text and HUD banners.
  - Stop: "Shut down server" uses the IPC Shutdown request; in installed mode it goes through the elevation helper.
- **Single instance.** Named mutex `Local\FFinder-Tray-SingleInstance`; a second `ffinder tray` signals the first instance through a named event (interpreted as "show HUD") and exits.
- **Exit tray** leaves the service running. A portable child service process is left detached; this is documented behavior.

## 9. HUD behavior

- Close request is intercepted (eframe viewport close handling) and converted to hide; search state persists; the tray re-shows the window.
- `FFinderGuiState` gains explicit service-connection states surfaced as banners: Disconnected, Connecting, Restarting, RebuildRequired (existing health), ShuttingDown. Auto-retry with backoff replaces the current "click again" recovery; actions are disabled while the service is unavailable.
- `ffinder gui` (compatibility mode) keeps today's plain-window behavior.

## 10. Startup registration

Neither mechanism requires the UI to remain open.

- **Service at boot:** `ffinder admin service install --auto-start` (elevated) creates the service with `SERVICE_AUTO_START` (extends the existing `WindowsServiceManager` install path, which currently hardcodes `SERVICE_DEMAND_START`).
- **Tray at login:** `ffinder admin startup enable` writes HKCU `Software\Microsoft\Windows\CurrentVersion\Run` value `FFinderTray` = `"<exe>" tray`; `disable` removes it; `status` reports it.

## 11. Packaging

- `scripts/package-release.ps1` builds and stages a single `ffinder.exe` (plus MSVC runtime DLLs and docs) into the portable zip; SHA256SUMS and metadata updated accordingly.
- `scripts/invoke-scm-smoke.ps1` and `scripts/test-scm-smoke.ps1` switch the service binPath to `"<exe>" service --windows-service --folder-root-config "<cfg>"`.
- MSI remains deferred (`-NoMsi` stays mandatory).

## 12. Failure handling summary

| Failure | Behavior |
|---|---|
| Service unavailable at HUD action | Banner + auto-retry with backoff; actions disabled |
| Service restarting/rebuilding | Status-driven banner (existing `ServiceHealth` surfaced) |
| Watcher buffer overflow | Forced reconcile of the root |
| Root offline (unplugged/unshared) | Root marked offline; retried with backoff; reconciled on recovery |
| Service killed/crashed (portable) | Tray restarts child with bounded backoff |
| Service stopped (installed) | Tray offers Start (elevated); HUD shows Disconnected |
| Events missed while service down | Startup forced reconcile of all roots |
| Unauthorized Shutdown request | Denied with structured reason; logged in status |

## 13. Deferred (unchanged limitations)

MSI installer; code signing; ACL-aware result filtering; multi-client concurrent pipe serving (still sequential, one request per connection); global hotkey; ReFS/removable/network-share smoke; worker pool; authorization hardening beyond the Shutdown verb; production index-on-disk default for the service (in-memory + persisted folder-root config remains).

## 14. Testing

- **Unit:** dispatch/arg parsing for all new subcommands; startup-registration planning; shutdown-authorization decision logic behind traits; tray state machine behind an FFI-shim trait.
- **IPC:** protocol v2 codec round-trips; live named-pipe tests for Shutdown accepted (same user), denied (non-admin against SCM-mode policy object), and negotiation 1↔2; interruptible-accept stop test.
- **Windows integration:** thread-hosted watcher against a real temp directory (create/modify/rename/delete/overflow); reconciliation recovery after simulated downtime; live SCM install/uninstall adapter smoke (existing pattern).
- **Startup/lifecycle:** HKCU Run key enable/disable/status round-trip (test hive path injection); service install `--auto-start` plan tests.
- **Packaging:** `test-release-packaging.ps1` updated for single-binary staging; `test-scm-smoke.ps1` updated for the new binPath.
- **VM smoke (clean Windows VM):** service startup → tray connect → HUD open/search → HUD close (service keeps indexing, tray alive) → file create/update detected → service restart → UI reconnect → authorized shutdown → restart recovery → uninstall cleanup. JSON+Markdown evidence per existing `artifacts/scm-smoke` conventions.

## 15. Clean-room note

All names, tray menu wording, UI layout, IPC protocol, and file formats in this design are original FFinder work. Nothing is derived from Everything or any other product's assets, protocols, or implementation details; only public Microsoft API documentation informs the Win32 usage.
