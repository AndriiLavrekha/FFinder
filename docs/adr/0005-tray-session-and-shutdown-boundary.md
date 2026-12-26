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

## 2026-12-21 amendment for hidden windows

Local validation reproduced a hidden eframe viewport that stopped servicing the single-instance event after the first Close. Windows can stop delivering redraws for an invisible window. Use a window-owned [SetTimer](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-settimer) callback to post WM_PAINT on the HUD thread while hidden. The callback receives the owning HWND from Windows, carries no Rust pointers and transfers no data. Destroying the window removes its timer. Preserve eframe ownership of focus and visibility. Verify repeated close, relaunch, search and shutdown on Windows.

## Phase 5 notification area

Use a hidden, unowned top-level tool window to receive the TaskbarCreated broadcast after Explorer restarts. Message-only windows do not receive broadcasts. Load the shared icon resource from the executable at the Windows small-icon size. The tray thread owns the callback state throughout window creation, dispatch and destruction. The first interactive launch shows the HUD. Explicit tray startup stays quiet. Only the launching process detaches from a standalone console, and background children use CREATE_NO_WINDOW. Command-line clients keep their existing standard handles.

## Phase 7 Explorer recovery

Only the tray thread schedules the retry timer on its own hidden tool window. An Explorer taskbar creation message attempts to restore the shared module icon immediately and retries at most three times. Kill the timer on completion or exhaustion. If recovery fails, surface the HUD so the user has a working window. The opt-in native regression test removes only its own notification icon, sends taskbar and left-click notifications only to its own window, and checks delivery. It does not restart Explorer or change taskbar settings.

## 2026-12-23 amendment for the keyboard shortcut

A global shortcut opens the search window from any program. The tray thread registers it for its own hidden window with [RegisterHotKey](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey), because Windows ties a registration to the thread that owns the window.

- FFinder sees only this one key combination. A keyboard hook was rejected, because it would see everything the user types.
- The GUI posts the modifier bits and the key code as integers to the tray window. No pointers cross threads.
- A combination needs two of Ctrl, Alt and Shift, so that FFinder cannot take keys such as Ctrl+C from every program.
- Windows refuses a combination that another program holds. The tray thread reports that, and Settings shows it.
- The search window can be hidden, and Windows does not redraw hidden windows. The tray thread therefore posts the same `WM_PAINT` as the hidden-window timer, so that the window opens without waiting for that timer.
- The registration ends with the tray window.

On keyboard layouts with AltGr, Windows treats AltGr as Ctrl+Alt. The default Ctrl+Alt+F then also reacts to AltGr+F. The user can change it or turn it off.

## 2026-12-26 Windows sign-in

The current per-user application starts in the interactive session at sign-in. Settings reads the registration when opened. Only a deliberate change can register FFinder. Loading a profile never changes Windows startup.

- Windows Installer owns `FFinderInstalledTray` through the optional `LoginStartup` feature. Its command is `"<exe>" tray --login`. The app stores only the window choice in `HKCU\Software\FFinder\ShowWindowAtSignIn`. A value of `1` opens search. Existing users without a value keep background startup. A plain `tray` launch, including a quiet update restart, stays hidden.
- The portable copy owns `FFinderTray`. Its command is `"<exe>"` for search or `"<exe>" tray` for background startup. Disabling startup removes that value.

The [registry adapter](../../crates/ffinder-app/src/startup_registry.rs) uses the existing Windows bindings for `RegGetValueW`, `RegSetKeyValueW` and `RegDeleteKeyValueW`. Each call uses the current user's hive, with no retained handles. The [installer adapter](../../crates/ffinder-app/src/installed_startup.rs) checks the installation path, feature state and quoted command. Settings runs these operations off the UI thread and reports failures.
