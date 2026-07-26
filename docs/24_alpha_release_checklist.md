# Alpha Release Checklist

Status: Phase 09 release gate

Use this checklist before publishing any public alpha artifact.

## Build And Package

- [ ] Build on Windows with the repository Rust toolchain.
- [ ] Run `scripts/verify-rust.ps1`.
- [ ] Run `scripts/test-release-packaging.ps1`.
- [ ] Run `scripts/package-release.ps1 -Version <version> -NoMsi`.
- [ ] Confirm `FFinder-<version>-windows-x64.zip` exists.
- [ ] Confirm `SHA256SUMS.txt` includes every uploaded artifact.
- [ ] Confirm `RELEASE-METADATA.txt` labels unsigned and MSI status.

## Artifact Contents

- [ ] `FFinder-<version>-windows-x64.msi` (per-machine installer)
- [ ] `FFinder-<version>-windows-x64.zip` (portable), containing:
- [ ] `bin/ffinder.exe` (single unified binary; no other executables)
- [ ] `README.md`
- [ ] `LICENSE`
- [ ] `LICENSE-MIT`
- [ ] `LICENSE-APACHE`
- [ ] `NOTICE`
- [ ] `SECURITY.md`
- [ ] user guide
- [ ] admin guide
- [ ] troubleshooting guide
- [ ] security model
- [ ] known limitations
- [ ] release notes template

## Manual Smoke

- [ ] Extract portable ZIP on a clean Windows machine or VM.
- [ ] Verify the ZIP checksum.
- [ ] Run `bin\ffinder.exe status --output human`.
- [ ] Run `bin\ffinder.exe tray`; confirm the tray icon appears and the portable service starts.
- [ ] Open the search window from the tray; close it; confirm the tray and service keep running and the window reopens from the tray.
- [ ] Create a file under a configured folder root; confirm it appears in search results.
- [ ] Use the tray's "Shut down server"; confirm the service stops and the HUD shows the disconnected banner.
- [ ] Confirm service-unavailable messaging is actionable when no service is running.
- [ ] Confirm GUI warning about local system-wide metadata visibility appears.
- [ ] Confirm docs explain that portable mode does not install a service automatically and how `ffinder admin` configures startup.

## MSI Smoke

Run only on a disposable Windows VM or clean smoke machine (installing the
service needs administrator rights).

- [ ] Verify the MSI checksum against `SHA256SUMS.txt`.
- [ ] Interactive install with all boxes ticked; confirm the configuration page shows the service, auto-start, tray-at-login, PATH, and shortcut checkboxes.
- [ ] After install: `sc.exe qc FFinderService` shows `AUTO_START` and a binPath of `"...\ffinder.exe" service --windows-service`; the service is RUNNING.
- [ ] The tray HKCU Run value `FFinderTray` exists for the installing user; the Start-menu shortcut launches the tray; a new terminal resolves `ffinder`.
- [ ] The launch-on-exit checkbox starts the tray.
- [ ] Silent install on a second clean VM: `msiexec /i FFinder-<version>-windows-x64.msi /qn INSTALL_SERVICE=1 SERVICE_AUTOSTART=0 ADD_TO_PATH=1`; confirm the service is demand-start and PATH is updated.
- [ ] Uninstall (`msiexec /x ... /qn`): service removed, shortcut gone, PATH entry removed, installing-user Run value gone, `%ProgramData%\FFinder` retained.
- [ ] Major-upgrade check: install version N, then version N+1; confirm N is removed and N+1 runs.

## Elevated SCM Smoke

Run only from an elevated PowerShell on a disposable Windows VM or clean smoke machine.

- [ ] Extract the portable ZIP to `C:\Program Files\FFinder`.
- [ ] Confirm `C:\Program Files\FFinder\bin\ffinder.exe` exists.
- [ ] From the repository checkout, capture a non-mutating preflight. This writes evidence under `artifacts/scm-smoke` but does not pass the lifecycle gate:

```powershell
.\scripts\invoke-scm-smoke.ps1 `
  -ServiceHostPath 'C:\Program Files\FFinder\bin\ffinder.exe' `
  -FolderRootConfigPath 'C:\ProgramData\FFinder\folder-roots.ffroots'
```

- [ ] Run the elevated clean-machine lifecycle execution and retain its evidence directory:

```powershell
.\scripts\invoke-scm-smoke.ps1 `
  -ServiceHostPath 'C:\Program Files\FFinder\bin\ffinder.exe' `
  -FolderRootConfigPath 'C:\ProgramData\FFinder\folder-roots.ffroots' `
  -Execute
```

- [ ] Exercise the admin lifecycle from an elevated prompt: `ffinder admin service install --auto-start`, reboot, confirm the service is RUNNING and the tray reconnects, then `ffinder admin service uninstall`.
- [ ] With an existing stopped service, run elevated `ffinder admin service start`; confirm it reaches RUNNING without a second registration.
- [ ] Record one intentionally failed start on the disposable VM and confirm the command reports the lifecycle action, service name, SCM operation/Win32 code, and configuration/event-log recovery guidance.
- [ ] After that failed start, run elevated `ffinder admin service uninstall`; confirm `sc.exe query FFinderService` reports `1060` and retained `%ProgramData%\FFinder` data follows the documented policy.
- [ ] Confirm a non-elevated `ffinder admin shutdown` against the installed service is denied (exit 6) and the elevated path succeeds.

Do not mark start/stop/reboot-start behavior as passed until the `-Execute` command has been run from an elevated shell on a clean Windows machine or VM and the recorded service status transitions show a successful lifecycle and cleanup.

## Live ReFS Smoke

Run only on a clean Windows machine or VM with an explicitly identified ReFS volume.

- [ ] Record Windows version, volume root, and whether the volume reports `FILE_SUPPORTS_USN_JOURNAL`.
- [ ] Run the ReFS capability classifier tests:

```powershell
$env:RUSTC = (& rustup which rustc).Trim()
$env:RUSTDOC = (& rustup which rustdoc).Trim()
rustup run stable cargo test -p ffinder-winfs-usn --test drive_discovery fixed_ntfs_and_refs_roots_report_usn_identity_capabilities -- --exact
```

- [ ] If a suitable ReFS USN volume exists, record the manual journal-query/read behavior separately from NTFS smoke evidence.
- [ ] Do not mark ReFS indexing as supported until the ReFS-specific journal-read and path reconstruction policy are implemented and verified.

## Release Review

- [ ] Release notes list known limitations.
- [ ] Unsigned artifacts are labeled clearly.
- [ ] No telemetry is enabled.
- [ ] No proprietary names, assets, screenshots, or documentation text are included.
- [ ] Public release remains a draft until artifacts and notes are manually reviewed.
