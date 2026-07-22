# FFinder Admin Guide

Status: pre-alpha operations guide

FFinder currently provides local CLI/GUI clients, a portable service-host executable, and tested IPC/service-core boundaries. Production Windows service installation is not yet part of the repository.

## Service Posture

Current service-related behavior:

- IPC uses local Windows named pipes in the implemented transport tests.
- `ffinder-service-host.exe` can host bounded named-pipe requests over the persisted folder-root config path in foreground mode.
- `ffinder-service-host.exe --windows-service` registers with the Windows Service Control Manager dispatcher, reports service status, and runs the same named-pipe service host loop.
- The service-host crate includes a pure lifecycle planning model and a Windows-only Service Control Manager adapter for install/start/stop/uninstall calls.
- Live SCM install/start/stop/uninstall checks are ignored/manual because they require elevation and mutate machine service state.
- The server captures the connected client's Windows SID and ignores client-supplied SID fields.
- The default pipe descriptor is project-owned and documented in `docs/implementation-phases/04-ipc-protocol.md`.
- CLI/GUI clients remain unprivileged and do not bypass service-side authorization.

Current service gaps:

- no recorded elevated Service Control Manager install/start/stop/delete smoke checklist run;
- no graceful cancellation contract for active IPC work during service stop;
- no boot-start service lifecycle;
- no production multi-client worker pool;
- no installer-owned service account or ACL hardening;
- no MSI install/repair/uninstall behavior.

## SCM Smoke Evidence

Use the runner from a repository checkout to capture a non-mutating preflight
and a planned lifecycle record. It writes one JSON and Markdown evidence pair
under `artifacts/scm-smoke` for every invocation. A dry-run is evidence of
runner configuration only; it is not a successful service lifecycle result.

```powershell
# Non-mutating preflight and evidence capture.
.\scripts\invoke-scm-smoke.ps1 `
  -ServiceHostPath 'C:\Program Files\FFinder\bin\ffinder-service-host.exe' `
  -FolderRootConfigPath 'C:\ProgramData\FFinder\folder-roots.ffroots'
```

Run this command only from an elevated PowerShell on a clean Windows machine
or VM when you are ready to exercise SCM. The runner refuses to change an
existing `FFinderService`; it only cleans up a registration it created itself.

```powershell
# Elevated clean-machine lifecycle execution.
.\scripts\invoke-scm-smoke.ps1 `
  -ServiceHostPath 'C:\Program Files\FFinder\bin\ffinder-service-host.exe' `
  -FolderRootConfigPath 'C:\ProgramData\FFinder\folder-roots.ffroots' `
  -Execute
```

## Portable Deployment

Portable ZIP artifacts are intended for preview and test use. They include `bin/ffinder-service-host.exe` and the required MSVC runtime DLLs beside the Windows binaries, but do not install a service, add PATH entries, configure boot startup, or modify machine-wide configuration.

For repeatable local packaging:

```powershell
.\scripts\package-release.ps1 -Version 0.4.0-preview -NoMsi
```

The script builds release binaries unless `-SkipBuild` is provided, assembles a portable ZIP, and writes `SHA256SUMS.txt`.

For local smoke testing without installation, run the service host explicitly:

```powershell
.\bin\ffinder-service-host.exe --request-limit 100
```

Omit `--request-limit` only when you intentionally want the foreground process to keep serving requests.

## Data Retention

The current portable package does not create an installer-managed data directory. Future installer work must document:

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
