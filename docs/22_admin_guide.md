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

## Startup Registration

- Service at boot: `ffinder admin service install --auto-start` from an
  elevated prompt.
- Tray at login: `ffinder admin startup enable` (per-user HKCU Run value
  `FFinderTray`; no elevation). `disable` removes it; `status` reports it.

Neither registration requires the UI to remain open.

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
