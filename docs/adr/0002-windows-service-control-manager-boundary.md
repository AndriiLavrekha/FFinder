# ADR 0002: Windows Service Control Manager Boundary

Status: accepted

Date: 2026-07-07

## Context

Remaining-work remediation needs a production service lifecycle boundary for the packaged `ffinder-service-host.exe`. That requires Windows Service Control Manager (SCM) calls and therefore new unsafe Rust. The repository unsafe-code policy requires an ADR before adding a new unsafe boundary.

Primary Microsoft sources used for this decision:

- `OpenSCManagerW`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-openscmanagerw
- `CreateServiceW`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-createservicew
- `OpenServiceW`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-openservicew
- `StartServiceW`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-startservicew
- `ControlService`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-controlservice
- `DeleteService`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-deleteservice
- `CloseServiceHandle`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-closeservicehandle
- `StartServiceCtrlDispatcherW`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-startservicectrldispatcherw
- `RegisterServiceCtrlHandlerW`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-registerservicectrlhandlerw
- `SetServiceStatus`: https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-setservicestatus

## Decision

Add a Windows-only SCM adapter inside `crates/ffinder-service-host`. The public boundary is safe Rust:

- `ServiceManager` trait for install/start/stop/uninstall operations;
- `WindowsServiceManager` implementation;
- `ServiceManagerError` with stable wrong-action, unsupported-platform, invalid-string, and Win32 operation/code variants;
- `--windows-service` service-host mode that enters the SCM dispatcher, registers a control handler, reports pending/running/stopped states, and hosts the existing IPC service loop;
- pure command-line construction and action validation helpers covered by normal tests;
- ignored live SCM smoke tests because install/uninstall requires elevation and mutates machine service state.

The adapter uses documented SCM APIs only. It passes NUL-terminated UTF-16 strings, closes SCM/service handles through an RAII wrapper, maps Win32 failures without panicking, reports service status through a small runtime boundary, and keeps raw handles/pointers private to the module. MSI workflow polish remains deferred; this ADR only accepts the low-level SCM adapter and service runtime boundary.

## Consequences

- New unsafe code is allowed only in the SCM adapter/service runtime module of `crates/ffinder-service-host`.
- Normal CI/local verification must not install or remove services.
- Elevated manual smoke must be documented separately before release claims.
- Service account choice, delayed-auto-start, recovery actions, upgrade migration, MSI custom actions, and installer rollback remain future work.

## Validation

- Unit tests must cover service binary path construction, lifecycle action validation, and Win32 error mapping.
- Unit tests must cover service-mode argument parsing and pure runtime status mapping.
- Live install/start/stop/uninstall tests must remain `#[ignore]` and require explicit elevated execution.
- `scripts/verify-rust.ps1`, focused service-host tests, focused clippy, and `rtk git diff --check` must pass before merging.
