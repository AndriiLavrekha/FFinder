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

- [ ] `bin/ffinder.exe`
- [ ] `bin/ffinder-gui.exe`
- [ ] `bin/ffinder-service-host.exe`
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
- [ ] Run `bin\ffinder-gui.exe`.
- [ ] Confirm service-unavailable messaging is actionable when no service is running.
- [ ] Confirm GUI warning about local system-wide metadata visibility appears.
- [ ] Confirm docs explain that portable mode does not install a service.

## Elevated SCM Smoke

Run only from an elevated PowerShell on a disposable Windows VM or clean smoke machine.

- [ ] Extract the portable ZIP to `C:\Program Files\FFinder`.
- [ ] Confirm `C:\Program Files\FFinder\bin\ffinder-service-host.exe` exists.
- [ ] Create the config directory if needed:

```powershell
New-Item -ItemType Directory -Path 'C:\ProgramData\FFinder' -Force
```

- [ ] From the repository checkout, run the ignored SCM adapter smoke:

```powershell
$env:RUSTC = (& rustup which rustc).Trim()
$env:RUSTDOC = (& rustup which rustdoc).Trim()
rustup run stable cargo test -p ffinder-service-host --test scm_adapter live_windows_service_manager_install_uninstall_smoke -- --ignored --exact
```

- [ ] Confirm the registered service binary path includes `--windows-service`:

```powershell
sc.exe qc FFinderService
```

- [ ] Run and record:

```powershell
sc.exe query FFinderService
sc.exe start FFinderService
sc.exe query FFinderService
sc.exe stop FFinderService
sc.exe query FFinderService
sc.exe delete FFinderService
```

Do not mark start/stop/reboot-start behavior as passed until these commands have been run from an elevated shell on a clean smoke machine and the observed service status transitions are recorded.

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
