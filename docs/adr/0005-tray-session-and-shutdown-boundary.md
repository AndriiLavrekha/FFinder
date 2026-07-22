# ADR 0005: Tray Session Boundary and Shutdown Authorization

- Status: Accepted
- Date: 2026-07-22
- Related: `docs/35_unified_app_shell.md`,
  `docs/superpowers/specs/2026-07-22-unified-app-shell-design.md`,
  ADR 0002 (SCM boundary), ADR 0003 (folder watcher boundary)

## Context

FFinder ships one executable containing a background service role and a
per-user tray/HUD role. Windows services run in Session 0, which has no
interactive desktop: a service process cannot safely own tray icons or
windows. The tray needs Win32 shell APIs (`Shell_NotifyIconW`, hidden
message window, `TrackPopupMenu`), per-session single-instance
coordination, per-user startup registration, and an authorized way to stop
the service. The repository policy requires hand-written FFI behind
private modules with RAII handle ownership instead of external Windows
crates.

## Decision

1. **Separate role processes.** The service role and the tray/UI role run
   as separate processes in the same binary, connected only through the
   named-pipe IPC boundary. No UI code executes inside the service
   process.
2. **Tray FFI boundary.** The tray icon lives in a private `tray_sys`
   module (`crates/ffinder-app/src/tray_shell.rs`): a hidden
   message-window class, `Shell_NotifyIconW` NIM_ADD/NIM_DELETE, a
   WM_APP-range callback message, and `TrackPopupMenu(TPM_RETURNCMD)`.
   The window procedure owns a boxed state pointer attached in
   WM_NCCREATE and reclaimed exactly once in WM_DESTROY. All business
   logic stays in the pure, unit-tested `TrayController`.
3. **Single instance.** A session-scoped (`Local\`) named mutex decides
   the primary tray; a named auto-reset event lets a secondary invocation
   request show-HUD before exiting
   (`crates/ffinder-app/src/single_instance.rs`).
4. **Startup registration.** The tray registers per-user startup through
   the HKCU Run key (`crates/ffinder-app/src/startup_registry.rs`); the
   service registers boot startup through `CreateServiceW` with
   `SERVICE_AUTO_START` behind the existing SCM adapter (ADR 0002).
5. **Shutdown authorization.** The IPC `Shutdown` request is authorized
   server-side against the transport-captured impersonation token:
   `CheckTokenMembership` against the well-known BUILTIN\Administrators
   SID for the installed service, exact canonical-SID equality with the
   service process owner for the portable user-process service, and
   deny-by-default otherwise. UAC-filtered administrator tokens are
   denied by design; `ShellExecuteW` with the `runas` verb (UAC consent)
   is the elevation gate for installed-mode start/shutdown from the tray.
6. **Client impersonation cap.** Pipe clients connect with
   `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`, capping server-side
   impersonation of the client at identification level so a process
   squatting the pipe name cannot act with a connecting client's token.

## Alternatives considered

- **Tray inside the service process** — rejected: Session 0 isolation
  makes interactive UI in a service unsafe and unsupported.
- **External Windows crates (`windows-service`, `tray-icon`)** — rejected
  by the repository dependency policy; the required API surface is small
  and documented.
- **SCM-only shutdown** — rejected: the portable user-process service has
  no SCM identity; the authorized IPC verb covers both modes with
  fail-closed defaults.
- **Envelope-supplied identity for authorization** — rejected: client
  envelopes are spoofable; only the server-side impersonation capture is
  trusted.

## Consequences

- The unsafe FFI surface grows by four small, private modules (tray
  shell, single instance, startup registry, shell-execute helper), each
  RAII-owned and documented.
- Tray interaction cannot be exercised by unit tests; it is covered by
  the pure controller tests plus the manual/VM smoke checklist.
- Authorization behavior differs between elevated and non-elevated test
  environments; the transport tests branch on the process's own
  effective Administrators membership.
