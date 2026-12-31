# Unified Application Shell

> Releases use the per-user mode only, called *portable* below, also for the installed copy. The machine service is disabled: `ffinder admin service install` and `start` refuse to run. See [the security model](25_security_model.md).

FFinder ships one primary executable, `ffinder.exe`, which contains every
role of the application. The design is specified in
`docs/superpowers/specs/2026-07-22-unified-app-shell-design.md` and the
Session 0 / shutdown-authorization boundary is recorded in ADR 0005.

## Roles and dispatch

The first argument selects the role; anything else falls through to the
existing CLI verbs unchanged.

| Invocation | Role |
|---|---|
| `ffinder service [--pipe S] [--folder-root-config P] [--request-limit N] [--windows-service]` | Background service. Console mode is the portable user-process service; `--windows-service` enters the SCM dispatcher for the installed service. `--request-limit` keeps the bounded development loop. |
| `ffinder` | Start the tray and open the search window. |
| `ffinder tray` | Start the per-user tray with the search window hidden. |
| `ffinder tray --login` | Windows Installer's sign-in command. Show search only if the user chose that option in Settings. |
| `ffinder gui` | Plain search window without a tray (compatibility/diagnostics). |
| `ffinder admin ...` | Administrative commands (see below). |
| anything else | Existing CLI verbs (`search`, `status`, `folders`, `diagnostics`, ...), byte-compatible with the previous `ffinder` CLI. |

A Windows service runs in Session 0 and cannot own visible UI, so the
service role and the tray/UI role always run as separate processes
connected through the named-pipe IPC boundary.

## Background service role

- Serves search and status requests over the named pipe (default segment
  `ffinder-service`).
- Watches every configured folder root with thread-hosted
  `ReadDirectoryChangesW` watchers and incorporates new, changed, renamed,
  and deleted files through scheduled reconciliation.
- Recovers from downtime: every configured root is force-reconciled at
  service startup, so files created while the service was stopped appear
  after restart.
- Roots that are offline (unplugged, unshared, deleted) are reported
  offline and retried with backoff.
- Stops only through an authorized channel: the SCM (installed service) or
  an authorized IPC `Shutdown` request.

## Tray role

- Owns the tray icon and the HUD window. Closing the HUD hides it; search
  state is preserved, and the tray re-shows it instantly.
- Single instance per session: a second `ffinder tray` invocation asks the
  running tray to show the HUD and exits.
- Menu: Show/Hide search window, Refresh connection, service status line,
  Start/Restart service, Shut down server, Exit FFinder.
- Supervises the service. With no installed service (portable mode), the
  tray spawns `ffinder service` as an ordinary user process and restarts
  it with bounded backoff (1 s doubling to 60 s) if it exits unexpectedly.
  With an installed service, start and shutdown route through the
  elevation helper and the UAC prompt is the authorization gate.
- Exiting closes the window, the tray icon and the background service. Closing
  only the window keeps the tray and the service running.

## Shutdown authorization

`IpcRequest::Shutdown` (protocol version 2) is authorized server-side
against the client's impersonation token:

| Service mode | Policy |
|---|---|
| Installed (SCM) | Client token must hold enabled BUILTIN\Administrators membership. UAC-filtered tokens are denied by design; use the elevated helper. |
| Portable user process | Client SID must equal the service process owner's SID (same user). |
| Default (unconfigured) | Every shutdown request is denied. |

`sc.exe stop FFinderService` remains available for the installed service.

## Administrative commands

| Command | Effect |
|---|---|
| `ffinder admin shutdown [--pipe S]` | Sends the authorized IPC shutdown request. Exit codes: 0 accepted, 6 denied, 3 service unavailable. |
| `ffinder admin service install [--auto-start]` | Registers the Windows service (elevated). `--auto-start` selects automatic start at boot; the default is demand start. |
| `ffinder admin service uninstall` / `start` / `stop` | Manage the installed service (elevated). |
| `ffinder admin startup enable` | Enable background startup at sign-in for this account. No elevation needed. |
| `ffinder admin startup disable` / `status` | Remove or report the login registration. |

Both Settings and the command line use the same [per-user startup controls](adr/0005-tray-session-and-shutdown-boundary.md#2026-12-26-windows-sign-in). The tray starts or reconnects to the background indexer.

## Failure handling

| Failure | Behavior |
|---|---|
| Service unavailable in the HUD | Banner plus automatic retry with doubling backoff (1 s to 30 s); actions disabled |
| Service rebuilding | Banner; searching remains enabled |
| Watcher buffer overflow | Forced reconciliation of the root |
| Root offline | Reported offline; watcher retries with backoff and reopens on recovery |
| Portable service exits | Tray respawns it with bounded backoff |
| Installed service stopped | Tray offers Start (elevated); HUD shows the disconnected banner |
| Events missed while stopped | Startup forced reconciliation of all roots |
| Unauthorized shutdown request | Denied with a structured permission error |

## Deferred limitations

MSI installer, code signing, ACL-aware result filtering, multi-client
concurrent pipe serving (one request per connection), and
the ReFS/removable/network manual checks remain deferred; see
`docs/26_known_limitations.md`.
