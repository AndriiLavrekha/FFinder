# FFinder Admin Guide

Status: pre-alpha operations guide

FFinder ships one primary executable, `ffinder.exe`, containing the CLI,
the tray/HUD, and the background service role. See
`docs/35_unified_app_shell.md` for the role model.

## Service Posture

Current service-related behavior:

- IPC uses local Windows named pipes; the default segment is
  `ffinder-service` for every role.
- `ffinder.exe service` hosts the background service in the foreground as
  a portable user process: it serves named-pipe requests over the
  persisted folder-root config path, watches configured roots, and runs
  scheduled reconciliation until an authorized shutdown.
- `ffinder.exe service --windows-service` registers with the Windows
  Service Control Manager dispatcher, reports service status, runs the
  same autonomous service loop, and stops through the SCM control handler
  or an authorized IPC shutdown.
- `ffinder admin service install [--auto-start] | uninstall | start |
  stop` manage the installed service through the SCM adapter (elevated).
  `--auto-start` registers automatic start at boot; the default is demand
  start.
- Each `admin service` command performs exactly one SCM lifecycle action and
  returns a structured action, service name, SCM operation/error, and safe
  next step. Access denied directs the operator to an elevated prompt;
  missing registrations direct the operator to install first; failed starts
  direct the operator to inspect the executable, folder-root configuration,
  and Windows event logs. The command line renders that structure as an
  actionable error and preserves the documented exit code (`6` for access
  denied, `1` for other lifecycle failures).
- `service install` is registration-only: it does not start, stop, replace,
  or remove an existing service. `CreateServiceW` either creates the new
  registration or fails, so a failed install does not run compensating
  cleanup that could delete an existing service. Start it explicitly with
  `ffinder admin service start` or select automatic boot start with
  `--auto-start`.
- The IPC `Shutdown` request is authorized server-side: enabled
  BUILTIN\Administrators membership for the installed service, same-user
  SID for the portable service, deny by default. UAC-filtered tokens are
  denied by design; use an elevated prompt.
- The server captures the connected client's Windows SID and
  Administrators membership from the impersonation token and ignores
  client-supplied SID fields. Clients connect with identification-level
  impersonation quality of service.
- The default pipe descriptor is project-owned and documented in
  `docs/implementation-phases/04-ipc-protocol.md`.
- CLI/GUI/tray clients remain unprivileged and do not bypass service-side
  authorization.

Current service gaps:

- no installer-owned service account or ACL hardening;
- no production multi-client worker pool (one request per connection);
- no MSI install/repair/uninstall behavior;
- the unified-shell clean-VM smoke checklist has not been recorded yet.

## MSI Installer

The recommended install path is the per-machine MSI
(`FFinder-<version>-windows-x64.msi`). It is built alongside the portable
ZIP by `scripts/package-release.ps1` and requires administrator rights
(UAC) because it can install the Windows service.

Interactive install presents a configuration page with tick boxes:

- Install the FFinder background service (`INSTALL_SERVICE`, default on);
- Start the service automatically at boot (`SERVICE_AUTOSTART`, default on
  — otherwise the service is demand-start);
- Start the FFinder tray at login for the installing user
  (`TRAY_STARTUP`, default on);
- Add FFinder to the system PATH (`ADD_TO_PATH`, default off);
- Create a Start-menu shortcut (`STARTMENU_SHORTCUT`, default on);
- an exit-dialog checkbox launches the tray immediately.

Silent / scripted install sets the same properties on the command line:

```powershell
# Full install: auto-start service, tray at login, PATH, shortcut.
msiexec /i FFinder-<version>-windows-x64.msi /qn `
  INSTALL_SERVICE=1 SERVICE_AUTOSTART=1 TRAY_STARTUP=1 ADD_TO_PATH=1 STARTMENU_SHORTCUT=1

# Service only, demand-start, no per-user or PATH changes.
msiexec /i FFinder-<version>-windows-x64.msi /qn `
  INSTALL_SERVICE=1 SERVICE_AUTOSTART=0 TRAY_STARTUP=0 ADD_TO_PATH=0 STARTMENU_SHORTCUT=0

# Uninstall.
msiexec /x FFinder-<version>-windows-x64.msi /qn
```

The installed service is `FFinderService` running as LocalSystem with the
command line `ffinder.exe service --windows-service`; the folder-root
config path defaults to `%ProgramData%\FFinder\folder-roots.ffroots`.
Upgrades are major upgrades: installing a newer MSI removes the older
version first. Uninstall stops and removes the service, removes the
shortcut and PATH entry, and removes the installing user's tray Run value;
it retains `%ProgramData%\FFinder` and per-user profiles.

Per-user caveat: the MSI registers the tray at login only for the user who
runs the installer. Other users enable it themselves with
`ffinder admin startup enable`. The MSI is unsigned, like the portable ZIP.

## Startup Registration

- MSI: tick "Install the FFinder background service" + "Start automatically
  at boot", and "Start the FFinder tray at login".
- Service at boot without the MSI: `ffinder admin service install
  --auto-start` from an elevated prompt.
- Tray at login: `ffinder admin startup enable` (per-user HKCU Run value
  `FFinderTray`; no elevation). `disable` removes it; `status` reports it.

Neither registration requires the UI to remain open.

## Folder-Root Management

The tray/HUD Settings view is an unprivileged client of the same service
operations used by the CLI. When connected, it can add a configured root,
remove a root, refresh root state, or request an explicit forced rebuild.
It does not write the folder-root configuration file or scan folders directly.

The service remains authoritative for root freshness and its optional detail
text; `stale` and `offline` should be investigated using the displayed reason
and the troubleshooting guide. No last-successful-reconcile timestamp is
persisted today, so the GUI does not display an inferred timestamp. That data
will be introduced with the planned service-authoritative diagnostics timeline.

## SCM Smoke Evidence

Use the runner from a repository checkout to capture a non-mutating
preflight and a planned lifecycle record. It writes one JSON and Markdown
evidence pair under `artifacts/scm-smoke` for every invocation. A dry-run
is evidence of runner configuration only; it is not a successful service
lifecycle result.

```powershell
# Non-mutating preflight and evidence capture.
.\scripts\invoke-scm-smoke.ps1 `
  -ServiceHostPath 'C:\Program Files\FFinder\bin\ffinder.exe' `
  -FolderRootConfigPath 'C:\ProgramData\FFinder\folder-roots.ffroots'
```

## Lifecycle Recovery

For an existing stopped `FFinderService`, use the elevated command below;
it starts the registration in place and does not reinstall it:

```powershell
ffinder admin service start
```

If start fails, retain the rendered SCM operation and Win32 code, inspect the
Windows Application/System event logs and the executable/configuration paths,
then either correct the issue and retry or remove the registration:

```powershell
ffinder admin service uninstall
```

Uninstall remains valid after a failed start. It removes the registration;
it does not remove `%ProgramData%\FFinder` data.

Run this command only from an elevated PowerShell on a clean Windows
machine or VM when you are ready to exercise SCM. The runner refuses to
change an existing `FFinderService`; it only cleans up a registration it
created itself.

```powershell
# Elevated clean-machine lifecycle execution.
.\scripts\invoke-scm-smoke.ps1 `
  -ServiceHostPath 'C:\Program Files\FFinder\bin\ffinder.exe' `
  -FolderRootConfigPath 'C:\ProgramData\FFinder\folder-roots.ffroots' `
  -Execute
```

## Portable Deployment

Portable ZIP artifacts are intended for preview and test use. They include
the single `bin/ffinder.exe` and the required MSVC runtime DLLs, but do
not install a service, add PATH entries, or modify machine-wide
configuration. Per-user startup can still be configured with
`ffinder admin startup enable`.

For repeatable local packaging:

```powershell
.\scripts\package-release.ps1 -Version 0.5.0-preview -NoMsi
```

The script builds release binaries unless `-SkipBuild` is provided,
assembles a portable ZIP, and writes `SHA256SUMS.txt`.

For local smoke testing without installation, run the service role
explicitly:

```powershell
.\bin\ffinder.exe service --request-limit 100
```

`--request-limit` keeps the bounded development loop; omit it to run the
full autonomous service (watching plus reconciliation) until an
authorized shutdown (`ffinder admin shutdown` as the same user).

## Data Retention

The current portable package does not create an installer-managed data
directory. Future installer work must document:

- where service configuration is stored;
- where index snapshots and WAL/checkpoint files are stored;
- what uninstall removes;
- what uninstall intentionally retains;
- how to remove retained data manually.

## Release Review

Before publishing a public alpha, review:

- package contents include license and notice files;
- release notes list known limitations;
- unsigned artifacts are clearly labeled;
- checksums are attached;
- telemetry remains absent;
- service/IPC/security limitations are explicit.
