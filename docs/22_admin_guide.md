# FFinder Admin Guide

Status: pre-alpha operations guide

FFinder currently provides local CLI/GUI clients and tested IPC/service-core boundaries. Production Windows service installation is not yet part of the repository.

## Service Posture

Current service-related behavior:

- IPC uses local Windows named pipes in the implemented transport tests.
- The server captures the connected client's Windows SID and ignores client-supplied SID fields.
- The default pipe descriptor is project-owned and documented in `docs/implementation-phases/04-ipc-protocol.md`.
- CLI/GUI clients remain unprivileged and do not bypass service-side authorization.

Current service gaps:

- no production Service Control Manager registration;
- no boot-start service lifecycle;
- no production multi-client worker pool;
- no installer-owned service account or ACL hardening;
- no MSI install/repair/uninstall behavior.

## Portable Deployment

Portable ZIP artifacts are intended for preview and test use. They do not install a service, add PATH entries, or modify machine-wide configuration.

For repeatable local packaging:

```powershell
.\scripts\package-release.ps1 -Version 0.4.0-preview -NoMsi
```

The script builds release binaries unless `-SkipBuild` is provided, assembles a portable ZIP, and writes `SHA256SUMS.txt`.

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
